//! MCP protocol core for AI-assisted modeling.
//!
//! The transport is intentionally separate: a LAN/stdio adapter can feed JSON-RPC
//! messages into this module without allowing network threads to mutate the scene.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const PROTOCOL_VERSION: &str = "2025-11-25";
const MAX_QUEUE_LENGTH: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub enum ModelingCommand {
    AddPrimitive { kind: PrimitiveKind },
    DuplicateObject { object_index: usize },
    DeleteObject { object_index: usize },
    CreateMesh { vertices: Vec<[f32; 3]>, faces: Vec<Vec<usize>> },
    SelectFace { object_index: usize, face_index: usize },
    CreateHumanoidArmature { object_index: usize },
    AutoWeightMesh { object_index: usize },
    TransformObject { object_index: usize, axis: usize, operation: TransformOperation, amount: f32 },
    ExtrudeSelectedFace { object_index: usize, distance: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveKind { Cube, Plane, UvSphere }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformOperation { Translate, Rotate, Scale }

#[derive(Clone, Debug, PartialEq)]
pub struct QueuedModelingCommand {
    pub id: u64,
    pub command: ModelingCommand,
}

#[derive(Clone, Default)]
pub struct ModelingCommandQueue {
    inner: Arc<Mutex<VecDeque<QueuedModelingCommand>>>,
    next_id: Arc<AtomicU64>,
}

impl ModelingCommandQueue {
    fn push(&self, command: ModelingCommand) -> Result<u64, &'static str> {
        let mut queue = self.inner.lock().map_err(|_| "Modeling command queue is unavailable")?;
        if queue.len() >= MAX_QUEUE_LENGTH {
            return Err("Modeling command queue is full; wait for pending edits to finish");
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        queue.push_back(QueuedModelingCommand { id, command });
        Ok(id)
    }

    /// Called by the render thread. Only this thread applies commands to the scene.
    pub fn drain(&self) -> Vec<QueuedModelingCommand> {
        self.inner.lock().map(|mut queue| queue.drain(..).collect()).unwrap_or_default()
    }

    pub fn pending_count(&self) -> usize {
        self.inner.lock().map(|queue| queue.len()).unwrap_or(0)
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SceneObjectInfo {
    pub object_index: usize,
    pub vertex_count: usize,
    pub face_count: usize,
    pub bone_count: usize,
    pub selected_face: usize,
}

#[derive(Clone, Default)]
pub struct McpSceneSnapshot {
    inner: Arc<RwLock<Vec<SceneObjectInfo>>>,
}

impl McpSceneSnapshot {
    pub fn replace(&self, objects: Vec<SceneObjectInfo>) {
        if let Ok(mut current) = self.inner.write() { *current = objects; }
    }
    fn read(&self) -> Vec<SceneObjectInfo> {
        self.inner.read().map(|objects| objects.clone()).unwrap_or_default()
    }
}

#[derive(Clone)]
pub struct McpServerCore {
    queue: ModelingCommandQueue,
    scene: McpSceneSnapshot,
    allow_edits: Arc<AtomicBool>,
}

impl McpServerCore {
    pub fn new(queue: ModelingCommandQueue) -> Self { Self { queue, scene: McpSceneSnapshot::default(), allow_edits: Arc::new(AtomicBool::new(true)) } }

    pub fn with_scene(queue: ModelingCommandQueue, scene: McpSceneSnapshot) -> Self {
        Self::with_access(queue, scene, Arc::new(AtomicBool::new(true)))
    }

    pub fn with_access(queue: ModelingCommandQueue, scene: McpSceneSnapshot, allow_edits: Arc<AtomicBool>) -> Self {
        Self { queue, scene, allow_edits }
    }

    pub fn command_queue(&self) -> ModelingCommandQueue { self.queue.clone() }

    /// Handle one MCP JSON-RPC message. Notifications correctly produce no response.
    pub fn handle_message(&self, message: &Value) -> Option<Value> {
        let object = match message.as_object() {
            Some(value) => value,
            None => return Some(error_response(Value::Null, -32600, "Invalid Request")),
        };
        let id = object.get("id").cloned();
        let is_notification = id.is_none();
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return if is_notification { None } else { Some(error_response(id.unwrap(), -32600, "Invalid Request")) };
        }
        let method = match object.get("method").and_then(Value::as_str) {
            Some(value) => value,
            None => return if is_notification { None } else { Some(error_response(id.unwrap(), -32600, "Invalid Request")) },
        };
        let params = object.get("params").unwrap_or(&Value::Null);

        let result = match method {
            "initialize" => Some(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "maverick-8c", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Maverick-8C modeling tools edit the open scene. Commands are queued and applied on the app thread."
            })),
            "notifications/initialized" | "notifications/cancelled" => return None,
            "ping" => Some(json!({})),
            "tools/list" => Some(json!({ "tools": tool_definitions(self.allow_edits.load(Ordering::Acquire)) })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let arguments = params.get("arguments").unwrap_or(&Value::Null);
                if name == "scene_info" {
                    let snapshot = self.scene.read();
                    Some(json!({
                        "content": [{ "type": "text", "text": serde_json::to_string(&snapshot).unwrap_or_else(|_| "[]".into()) }],
                        "isError": false
                    }))
                } else if !self.allow_edits.load(Ordering::Acquire) {
                    Some(json!({ "content": [{ "type": "text", "text": "Editing is disabled. Enable Allow AI Edits in the AI MCP panel to modify the scene." }], "isError": true }))
                } else {
                    match self.call_tool(name, arguments) {
                        Ok(queued_id) => Some(json!({
                            "content": [{ "type": "text", "text": format!("Modeling command queued (id {}).", queued_id) }],
                            "isError": false
                        })),
                        Err(message) => Some(json!({
                            "content": [{ "type": "text", "text": message }],
                            "isError": true
                        })),
                    }
                }
            }
            _ => {
                return if is_notification { None } else { Some(error_response(id.unwrap(), -32601, "Method not found")) };
            }
        };

        if is_notification { None } else { Some(json!({ "jsonrpc": "2.0", "id": id.unwrap(), "result": result.unwrap_or(Value::Null) })) }
    }

    fn call_tool(&self, name: &str, args: &Value) -> Result<u64, String> {
        let command = match name {
            "add_primitive" => {
                let kind = match args.get("kind").and_then(Value::as_str) {
                    Some("cube") => PrimitiveKind::Cube,
                    Some("plane") => PrimitiveKind::Plane,
                    Some("uv_sphere") => PrimitiveKind::UvSphere,
                    _ => return Err("kind must be cube, plane, or uv_sphere".into()),
                };
                ModelingCommand::AddPrimitive { kind }
            }
            "create_mesh" => {
                let vertices = required_vertices(args)?;
                let faces = required_faces(args, vertices.len())?;
                ModelingCommand::CreateMesh { vertices, faces }
            }
            "duplicate_object" => ModelingCommand::DuplicateObject {
                object_index: required_usize(args, "object_index")?,
            },
            "delete_object" => ModelingCommand::DeleteObject {
                object_index: required_usize(args, "object_index")?,
            },
            "select_face" => ModelingCommand::SelectFace {
                object_index: required_usize(args, "object_index")?,
                face_index: required_usize(args, "face_index")?,
            },
            "create_humanoid_armature" => ModelingCommand::CreateHumanoidArmature {
                object_index: required_usize(args, "object_index")?,
            },
            "auto_weight_mesh" => ModelingCommand::AutoWeightMesh {
                object_index: required_usize(args, "object_index")?,
            },
            "transform_object" => {
                let object_index = required_usize(args, "object_index")?;
                let axis = match args.get("axis").and_then(Value::as_str) {
                    Some("x") | Some("X") => 0,
                    Some("y") | Some("Y") => 1,
                    Some("z") | Some("Z") => 2,
                    _ => return Err("axis must be x, y, or z".into()),
                };
                let operation = match args.get("operation").and_then(Value::as_str) {
                    Some("translate") => TransformOperation::Translate,
                    Some("rotate") => TransformOperation::Rotate,
                    Some("scale") => TransformOperation::Scale,
                    _ => return Err("operation must be translate, rotate, or scale".into()),
                };
                let amount = required_finite_number(args, "amount")?;
                if amount.abs() > 1000.0 { return Err("amount must be between -1000 and 1000".into()); }
                if operation == TransformOperation::Scale && !(0.001..=1000.0).contains(&amount) {
                    return Err("scale amount must be between 0.001 and 1000".into());
                }
                ModelingCommand::TransformObject { object_index, axis, operation, amount }
            }
            "extrude_selected_face" => {
                let object_index = required_usize(args, "object_index")?;
                let distance = required_finite_number(args, "distance")?;
                if distance.abs() > 1000.0 { return Err("distance must be between -1000 and 1000".into()); }
                ModelingCommand::ExtrudeSelectedFace { object_index, distance }
            }
            _ => return Err(format!("Unknown tool: {}", name)),
        };
        self.queue.push(command).map_err(str::to_owned)
    }
}

fn required_usize(args: &Value, key: &str) -> Result<usize, String> {
    args.get(key).and_then(Value::as_u64).and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| format!("{} must be a non-negative integer", key))
}

fn required_vertices(args: &Value) -> Result<Vec<[f32; 3]>, String> {
    let values = args.get("vertices").and_then(Value::as_array)
        .ok_or_else(|| "vertices must be an array of [x, y, z] coordinates".to_string())?;
    if values.is_empty() || values.len() > 5_000 {
        return Err("vertices must contain between 1 and 5000 entries".into());
    }
    values.iter().enumerate().map(|(index, value)| {
        let coordinates = value.as_array().ok_or_else(|| format!("vertex {} must be an array", index))?;
        if coordinates.len() != 3 { return Err(format!("vertex {} must contain exactly 3 coordinates", index)); }
        let mut point = [0.0_f32; 3];
        for axis in 0..3 {
            let number = coordinates[axis].as_f64().ok_or_else(|| format!("vertex {} coordinate {} must be numeric", index, axis))? as f32;
            if !number.is_finite() || number.abs() > 100_000.0 {
                return Err(format!("vertex {} coordinate {} is outside the allowed range", index, axis));
            }
            point[axis] = number;
        }
        Ok(point)
    }).collect()
}

fn required_faces(args: &Value, vertex_count: usize) -> Result<Vec<Vec<usize>>, String> {
    let values = args.get("faces").and_then(Value::as_array)
        .ok_or_else(|| "faces must be an array of vertex-index arrays".to_string())?;
    if values.is_empty() || values.len() > 5_000 {
        return Err("faces must contain between 1 and 5000 entries".into());
    }
    values.iter().enumerate().map(|(face_index, value)| {
        let indices = value.as_array().ok_or_else(|| format!("face {} must be an array", face_index))?;
        if !(3..=64).contains(&indices.len()) {
            return Err(format!("face {} must contain between 3 and 64 vertex indices", face_index));
        }
        let mut face = Vec::with_capacity(indices.len());
        for index in indices {
            let vertex = index.as_u64().and_then(|value| usize::try_from(value).ok())
                .ok_or_else(|| format!("face {} contains an invalid vertex index", face_index))?;
            if vertex >= vertex_count { return Err(format!("face {} references a vertex outside the mesh", face_index)); }
            if face.contains(&vertex) { return Err(format!("face {} contains duplicate vertex indices", face_index)); }
            face.push(vertex);
        }
        Ok(face)
    }).collect()
}

fn required_finite_number(args: &Value, key: &str) -> Result<f32, String> {
    let value = args.get(key).and_then(Value::as_f64).ok_or_else(|| format!("{} must be a number", key))? as f32;
    if value.is_finite() { Ok(value) } else { Err(format!("{} must be finite", key)) }
}

fn error_response(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tool_definitions(allow_edits: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "scene_info",
            "description": "Read current scene object indexes, mesh counts, armature counts, and selected face indexes.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "add_primitive",
            "description": "Add a cube, plane, or UV sphere as a new scene object.",
            "inputSchema": { "type": "object", "properties": {
                "kind": { "type": "string", "enum": ["cube", "plane", "uv_sphere"] }
            }, "required": ["kind"], "additionalProperties": false }
        }),
        json!({
            "name": "create_mesh",
            "description": "Create a new editable polygon mesh from local-space vertices and face index loops.",
            "inputSchema": { "type": "object", "properties": {
                "vertices": { "type": "array", "minItems": 1, "maxItems": 5000, "items": {
                    "type": "array", "minItems": 3, "maxItems": 3, "items": { "type": "number" }
                }},
                "faces": { "type": "array", "minItems": 1, "maxItems": 5000, "items": {
                    "type": "array", "minItems": 3, "maxItems": 64, "items": { "type": "integer", "minimum": 0 }
                }}
            }, "required": ["vertices", "faces"], "additionalProperties": false }
        }),
        json!({
            "name": "duplicate_object",
            "description": "Duplicate an existing scene object, including its mesh, modifiers, armature, and weights. The duplicate is offset slightly on X and becomes selected.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 }
            }, "required": ["object_index"], "additionalProperties": false }
        }),
        json!({
            "name": "delete_object",
            "description": "Delete an existing scene object. The final remaining object cannot be deleted.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 }
            }, "required": ["object_index"], "additionalProperties": false }
        }),
        json!({
            "name": "select_face",
            "description": "Set the active face on an object by its zero-based face index.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 },
                "face_index": { "type": "integer", "minimum": 0 }
            }, "required": ["object_index", "face_index"], "additionalProperties": false }
        }),
        json!({
            "name": "create_humanoid_armature",
            "description": "Add the built-in humanoid armature to an existing mesh object.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 }
            }, "required": ["object_index"], "additionalProperties": false }
        }),
        json!({
            "name": "auto_weight_mesh",
            "description": "Generate automatic bone weights for an object's existing armature.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 }
            }, "required": ["object_index"], "additionalProperties": false }
        }),
        json!({
            "name": "transform_object",
            "description": "Translate, rotate (radians), or scale one scene object along an axis.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 },
                "axis": { "type": "string", "enum": ["x", "y", "z"] },
                "operation": { "type": "string", "enum": ["translate", "rotate", "scale"] },
                "amount": { "type": "number" }
            }, "required": ["object_index", "axis", "operation", "amount"], "additionalProperties": false }
        }),
        json!({
            "name": "extrude_selected_face",
            "description": "Extrude the currently selected face on a scene object by a distance.",
            "inputSchema": { "type": "object", "properties": {
                "object_index": { "type": "integer", "minimum": 0 },
                "distance": { "type": "number" }
            }, "required": ["object_index", "distance"], "additionalProperties": false }
        })
    ];
    if !allow_edits { tools.truncate(1); }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: u64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    #[test]
    fn initialize_negotiates_supported_protocol() {
        let core = McpServerCore::new(ModelingCommandQueue::default());
        let response = core.handle_message(&request(1, "initialize", json!({}))).unwrap();
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(response["result"]["capabilities"]["tools"]["listChanged"], false);
    }

    #[test]
    fn tool_list_exposes_modeling_tools() {
        let core = McpServerCore::new(ModelingCommandQueue::default());
        let response = core.handle_message(&request(2, "tools/list", json!({}))).unwrap();
        assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 10);
    }

    #[test]
    fn read_only_mode_lists_only_scene_info_and_rejects_edits() {
        let queue = ModelingCommandQueue::default();
        let scene = McpSceneSnapshot::default();
        let access = Arc::new(AtomicBool::new(false));
        let core = McpServerCore::with_access(queue.clone(), scene, access);
        let listed = core.handle_message(&request(10, "tools/list", json!({}))).unwrap();
        assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 1);
        assert_eq!(listed["result"]["tools"][0]["name"], "scene_info");
        let denied = core.handle_message(&request(11, "tools/call", json!({
            "name": "add_primitive", "arguments": { "kind": "cube" }
        }))).unwrap();
        assert_eq!(denied["result"]["isError"], true);
        assert_eq!(queue.pending_count(), 0);
    }

    #[test]
    fn scene_info_returns_latest_snapshot() {
        let queue = ModelingCommandQueue::default();
        let scene = McpSceneSnapshot::default();
        scene.replace(vec![SceneObjectInfo { object_index: 0, vertex_count: 8, face_count: 6, bone_count: 0, selected_face: 1 }]);
        let core = McpServerCore::with_scene(queue, scene);
        let response = core.handle_message(&request(7, "tools/call", json!({
            "name": "scene_info", "arguments": {}
        }))).unwrap();
        let snapshot_text = response["result"]["content"][0]["text"].as_str().unwrap();
        assert!(snapshot_text.contains("vertex_count"));
        assert!(snapshot_text.contains("face_count"));
    }

    #[test]
    fn tool_call_queues_valid_command() {
        let queue = ModelingCommandQueue::default();
        let core = McpServerCore::new(queue.clone());
        let response = core.handle_message(&request(3, "tools/call", json!({
            "name": "add_primitive", "arguments": { "kind": "uv_sphere" }
        }))).unwrap();
        assert_eq!(response["result"]["isError"], false);
        assert_eq!(queue.drain()[0].command, ModelingCommand::AddPrimitive { kind: PrimitiveKind::UvSphere });
    }

    #[test]
    fn object_management_tools_queue_valid_indexes() {
        let queue = ModelingCommandQueue::default();
        let core = McpServerCore::new(queue.clone());
        for (id, name) in [(20, "duplicate_object"), (21, "delete_object")] {
            let response = core.handle_message(&request(id, "tools/call", json!({
                "name": name, "arguments": { "object_index": 2 }
            }))).unwrap();
            assert_eq!(response["result"]["isError"], false);
        }
        let commands = queue.drain();
        assert_eq!(commands[0].command, ModelingCommand::DuplicateObject { object_index: 2 });
        assert_eq!(commands[1].command, ModelingCommand::DeleteObject { object_index: 2 });
    }

    #[test]
    fn create_mesh_queues_valid_topology() {
        let queue = ModelingCommandQueue::default();
        let core = McpServerCore::new(queue.clone());
        let response = core.handle_message(&request(5, "tools/call", json!({
            "name": "create_mesh",
            "arguments": {
                "vertices": [[0,0,0],[1,0,0],[0,1,0]],
                "faces": [[0,1,2]]
            }
        }))).unwrap();
        assert_eq!(response["result"]["isError"], false);
        assert!(matches!(&queue.drain()[0].command, ModelingCommand::CreateMesh { .. }));
    }

    #[test]
    fn create_mesh_rejects_out_of_range_face_indices() {
        let core = McpServerCore::new(ModelingCommandQueue::default());
        let response = core.handle_message(&request(6, "tools/call", json!({
            "name": "create_mesh",
            "arguments": {
                "vertices": [[0,0,0],[1,0,0],[0,1,0]],
                "faces": [[0,1,3]]
            }
        }))).unwrap();
        assert_eq!(response["result"]["isError"], true);
    }

    #[test]
    fn rejects_non_finite_and_out_of_range_values() {
        let core = McpServerCore::new(ModelingCommandQueue::default());
        let response = core.handle_message(&request(4, "tools/call", json!({
            "name": "transform_object",
            "arguments": { "object_index": 0, "axis": "x", "operation": "translate", "amount": 1001.0 }
        }))).unwrap();
        assert_eq!(response["result"]["isError"], true);
    }

    #[test]
    fn notifications_have_no_response() {
        let core = McpServerCore::new(ModelingCommandQueue::default());
        assert!(core.handle_message(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    }
}
