use macroquad::prelude::{vec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::csg::BooleanOperation;
use crate::modeling::{Bone, BoneWeight, ComponentMode, ModelingMesh, Modifier};

const FORMAT_ID: &str = "MAVERICK-8C-PROJECT";
const FORMAT_VERSION: u32 = 2;
const MAX_OBJECTS: usize = 10_000;
const MAX_VERTICES_PER_OBJECT: usize = 1_000_000;
const MAX_FACES_PER_OBJECT: usize = 1_000_000;

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    format: String,
    version: u32,
    objects: Vec<MeshFile>,
    selected_object: usize,
}

#[derive(Serialize, Deserialize)]
struct MeshFile {
    vertices: Vec<[f32; 3]>,
    faces: Vec<Vec<usize>>,
    location: [f32; 3],
    rotation: [f32; 3],
    scale: [f32; 3],
    selected_face: usize,
    component_mode: String,
    edit_selection: bool,
    modifiers: Vec<ModifierFile>,
    #[serde(default)]
    bones: Vec<BoneFile>,
    #[serde(default)]
    selected_bone: Option<usize>,
    #[serde(default)]
    vertex_weights: Vec<Vec<WeightFile>>,
}

#[derive(Serialize, Deserialize)]
struct BoneFile {
    name: String,
    head: [f32; 3],
    tail: [f32; 3],
    parent: Option<usize>,
    #[serde(default)]
    pose_rotation: f32,
}

#[derive(Serialize, Deserialize)]
struct WeightFile { bone: usize, weight: f32 }

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ModifierFile {
    Mirror { x: bool, y: bool, z: bool },
    Subdivision { levels: u8 },
    Boolean { operation: String, vertices: Vec<[f32; 3]>, faces: Vec<Vec<usize>> },
    Bevel { width: f32, segments: u8 },
}

fn vector(value: Vec3) -> [f32; 3] { [value.x, value.y, value.z] }
fn point(value: [f32; 3]) -> Vec3 { vec3(value[0], value[1], value[2]) }

fn modifier_to_file(modifier: &Modifier) -> ModifierFile {
    match modifier {
        Modifier::Mirror { x, y, z } => ModifierFile::Mirror { x: *x, y: *y, z: *z },
        Modifier::Subdivision { levels } => ModifierFile::Subdivision { levels: *levels },
        Modifier::Boolean { operation, vertices, faces } => ModifierFile::Boolean {
            operation: match operation {
                BooleanOperation::Union => "union",
                BooleanOperation::Difference => "difference",
                BooleanOperation::Intersect => "intersect",
            }.to_string(),
            vertices: vertices.iter().copied().map(vector).collect(),
            faces: faces.clone(),
        },
        Modifier::Bevel { width, segments } => ModifierFile::Bevel { width: *width, segments: *segments },
    }
}

fn modifier_from_file(modifier: ModifierFile) -> Result<Modifier, String> {
    Ok(match modifier {
        ModifierFile::Mirror { x, y, z } => Modifier::Mirror { x, y, z },
        ModifierFile::Subdivision { levels } => Modifier::Subdivision { levels: levels.clamp(1, 3) },
        ModifierFile::Boolean { operation, vertices, faces } => {
            if vertices.len() > MAX_VERTICES_PER_OBJECT { return Err("Boolean modifier has too many vertices".into()); }
            validate_geometry(vertices.len(), &faces)?;
            let operation = match operation.as_str() {
                "union" => BooleanOperation::Union,
                "difference" => BooleanOperation::Difference,
                "intersect" => BooleanOperation::Intersect,
                _ => return Err("Project contains an unknown Boolean operation".into()),
            };
            Modifier::Boolean { operation, vertices: vertices.into_iter().map(point).collect(), faces }
        }
        ModifierFile::Bevel { width, segments } => Modifier::Bevel {
            width: width.clamp(0.001, 0.49),
            segments: segments.clamp(1, 8),
        },
    })
}

fn validate_geometry(vertex_count: usize, faces: &[Vec<usize>]) -> Result<(), String> {
    if faces.len() > MAX_FACES_PER_OBJECT { return Err("Project mesh has too many faces".into()); }
    for face in faces {
        if face.len() < 3 || face.len() > 4096 { return Err("Project contains an invalid polygon".into()); }
        if face.iter().any(|&index| index >= vertex_count) {
            return Err("Project mesh references a vertex that does not exist".into());
        }
    }
    Ok(())
}

impl From<&ModelingMesh> for MeshFile {
    fn from(mesh: &ModelingMesh) -> Self {
        Self {
            vertices: mesh.vertices.iter().copied().map(vector).collect(),
            faces: mesh.faces.clone(),
            location: vector(mesh.location),
            rotation: vector(mesh.rotation),
            scale: vector(mesh.scale),
            selected_face: mesh.selected_face,
            component_mode: match mesh.component_mode {
                ComponentMode::Vertex => "vertex",
                ComponentMode::Edge => "edge",
                ComponentMode::Face => "face",
            }.to_string(),
            edit_selection: mesh.edit_selection,
            modifiers: mesh.modifiers.iter().map(modifier_to_file).collect(),
            bones: mesh.bones.iter().map(|bone| BoneFile {
                name: bone.name.clone(),
                head: vector(bone.head),
                tail: vector(bone.tail),
                parent: bone.parent,
                pose_rotation: bone.pose_rotation,
            }).collect(),
            selected_bone: mesh.selected_bone,
            vertex_weights: mesh.vertex_weights.iter().map(|entries| entries.iter().map(|entry| WeightFile { bone: entry.bone, weight: entry.weight }).collect()).collect(),
        }
    }
}

impl TryFrom<MeshFile> for ModelingMesh {
    type Error = String;

    fn try_from(file: MeshFile) -> Result<Self, Self::Error> {
        if file.vertices.len() > MAX_VERTICES_PER_OBJECT { return Err("Project mesh has too many vertices".into()); }
        validate_geometry(file.vertices.len(), &file.faces)?;
        let component_mode = match file.component_mode.as_str() {
            "vertex" => ComponentMode::Vertex,
            "edge" => ComponentMode::Edge,
            "face" => ComponentMode::Face,
            _ => return Err("Project contains an unknown component selection mode".into()),
        };
        let modifiers = file.modifiers.into_iter().map(modifier_from_file).collect::<Result<Vec<_>, _>>()?;
        if file.bones.len() > 512 { return Err("Project armature has too many bones".into()); }
        for (index, bone) in file.bones.iter().enumerate() {
            if bone.name.trim().is_empty() || bone.name.len() > 128 {
                return Err("Project contains an invalid bone name".into());
            }
            if !bone.head.iter().chain(bone.tail.iter()).all(|v| v.is_finite()) {
                return Err("Project contains a bone with non-finite coordinates".into());
            }
            if point(bone.head).distance_squared(point(bone.tail)) < 1.0e-10 {
                return Err("Project contains a zero-length bone".into());
            }
            if bone.parent.map_or(false, |parent| parent >= index) {
                return Err("Project contains an invalid bone parent".into());
            }
        }
        if file.vertex_weights.len() > file.vertices.len() { return Err("Project has more weight sets than vertices".into()); }
        for entries in &file.vertex_weights {
            if entries.len() > 4 { return Err("A vertex may have at most four bone influences".into()); }
            let total: f32 = entries.iter().map(|entry| entry.weight).sum();
            if entries.iter().any(|entry| entry.bone >= file.bones.len() || !entry.weight.is_finite() || entry.weight < 0.0 || entry.weight > 1.0) || (!entries.is_empty() && (total - 1.0).abs() > 0.02) {
                return Err("Project contains invalid or unnormalized bone weights".into());
            }
        }
        let selected_bone = file.selected_bone.filter(|index| *index < file.bones.len());
        let bones = file.bones.into_iter().map(|bone| Bone {
            name: bone.name,
            head: point(bone.head),
            tail: point(bone.tail),
            parent: bone.parent,
            pose_rotation: if bone.pose_rotation.is_finite() { bone.pose_rotation.clamp(-std::f32::consts::PI, std::f32::consts::PI) } else { 0.0 },
        }).collect();
        let vertex_weights = file.vertex_weights.into_iter().map(|entries| entries.into_iter().map(|entry| BoneWeight { bone: entry.bone, weight: entry.weight }).collect()).collect();
        Ok(Self {
            vertices: file.vertices.into_iter().map(point).collect(),
            faces: file.faces,
            location: point(file.location),
            rotation: point(file.rotation),
            scale: point(file.scale),
            selected_face: file.selected_face,
            selected_vertex: None,
            selected_edge: None,
            component_mode,
            edit_selection: file.edit_selection,
            modifiers,
            bones,
            selected_bone,
            vertex_weights,
        })
    }
}

/// Encode the editable scene into the versioned native .mavz project format.
pub fn encode(objects: &[ModelingMesh], selected_object: usize) -> Result<Vec<u8>, String> {
    if objects.is_empty() || objects.len() > MAX_OBJECTS {
        return Err("A project must contain between 1 and 10,000 objects".into());
    }
    let file = ProjectFile {
        format: FORMAT_ID.to_string(),
        version: FORMAT_VERSION,
        objects: objects.iter().map(MeshFile::from).collect(),
        selected_object: selected_object.min(objects.len() - 1),
    };
    serde_json::to_vec(&file).map_err(|error| format!("Could not encode project: {error}"))
}

/// Decode and validate a .mavz project before replacing the active scene.
pub fn decode(bytes: &[u8]) -> Result<(Vec<ModelingMesh>, usize), String> {
    let file: ProjectFile = serde_json::from_slice(bytes)
        .map_err(|error| format!("Invalid .mavz project: {error}"))?;
    if file.format != FORMAT_ID { return Err("This file is not a Maverick-8C project".into()); }
    if !(1..=FORMAT_VERSION).contains(&file.version) {
        return Err(format!("Unsupported .mavz version {} (supported: 1-{})", file.version, FORMAT_VERSION));
    }
    if file.objects.is_empty() || file.objects.len() > MAX_OBJECTS {
        return Err("Project object count is outside the supported range".into());
    }
    let selected = file.selected_object.min(file.objects.len() - 1);
    let objects = file.objects.into_iter().map(ModelingMesh::try_from).collect::<Result<Vec<_>, _>>()?;
    Ok((objects, selected))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_and_vertex_weights_round_trip() {
        let mut mesh = ModelingMesh::default();
        mesh.add_humanoid_armature();
        assert_eq!(mesh.vertex_weights.len(), mesh.vertices.len());
        assert!(mesh.vertex_weights.iter().all(|entries| {
            !entries.is_empty() && (entries.iter().map(|entry| entry.weight).sum::<f32>() - 1.0).abs() < 1.0e-4
        }));
        mesh.selected_bone = Some(4);
        assert!(mesh.rotate_selected_bone(0.35));
        let bytes = encode(&[mesh], 0).expect("encode posed project");
        let (loaded, _) = decode(&bytes).expect("decode posed project");
        assert!((loaded[0].bones[4].pose_rotation - 0.35).abs() < 1.0e-5);
        assert_eq!(loaded[0].vertex_weights.len(), loaded[0].vertices.len());
        assert!((loaded[0].vertex_weights[0].iter().map(|entry| entry.weight).sum::<f32>() - 1.0).abs() < 1.0e-4);
    }

    #[test]
    fn armature_round_trip_preserves_hierarchy() {
        let mut mesh = ModelingMesh::default();
        mesh.add_humanoid_armature();
        let bytes = encode(&[mesh], 0).expect("encode rigged project");
        let (loaded, selected) = decode(&bytes).expect("decode rigged project");
        assert_eq!(selected, 0);
        assert_eq!(loaded[0].bones.len(), 12);
        assert_eq!(loaded[0].bones[1].parent, Some(0));
        assert_eq!(loaded[0].bones[5].name, "Forearm.L");
        assert_eq!(loaded[0].selected_bone, Some(1));
    }

    #[test]
    fn version_one_projects_without_armatures_still_load() {
        let bytes = encode(&[ModelingMesh::default()], 0).expect("encode project");
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        value["version"] = serde_json::Value::from(1);
        let object = value["objects"][0].as_object_mut().expect("object");
        object.remove("bones");
        object.remove("selected_bone");
        let legacy = serde_json::to_vec(&value).expect("legacy json");
        let (loaded, _) = decode(&legacy).expect("load v1 project");
        assert!(loaded[0].bones.is_empty());
    }
}
