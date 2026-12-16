use macroquad::prelude::*;
use std::collections::HashMap;
mod ui;
mod modeling;
mod csg;
mod project;
mod file_browser;
mod android_saf;
mod stl;
mod ply;
mod mcp;
mod mcp_http;
use csg::BooleanOperation;
use ui::{WorkspaceUi, Tool};
use modeling::{ComponentMode, ModelingMesh};

const PROJECT_PATH: &str = "untitled.mavz";

const CUBE_HALF: f32 = 1.0;
const GRID_EXTENT: i32 = 20;
const GRID_STEP: f32 = 1.0;
const MIN_DISTANCE: f32 = 2.8;
const MAX_DISTANCE: f32 = 40.0;

#[derive(Clone, Copy)]
struct OrbitCamera {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.72,
            pitch: 0.48,
            distance: 8.0,
        }
    }
}

impl OrbitCamera {
    fn position(self) -> Vec3 {
        let horizontal = self.distance * self.pitch.cos();
        self.target
            + Vec3::new(
                horizontal * self.yaw.sin(),
                self.distance * self.pitch.sin(),
                horizontal * self.yaw.cos(),
            )
    }

    fn frame(self) -> Camera3D {
        Camera3D {
            position: self.position(),
            target: self.target,
            up: Vec3::Y,
            fovy: 45.0,
            ..Default::default()
        }
    }

    fn orbit(&mut self, delta: Vec2) {
        self.yaw -= delta.x * 0.008;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.48, 1.48);
    }

    fn zoom(&mut self, amount: f32) {
        self.distance = (self.distance * (1.0 - amount * 0.0015))
            .clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    fn pan(&mut self, delta: Vec2) {
        let forward = (self.target - self.position()).normalize();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.distance * 0.0018;
        self.target += right * (-delta.x * scale) + up * (delta.y * scale);
    }
}

#[derive(Default)]
struct InputState {
    mouse_dragging: bool,
    previous_mouse: Vec2,
    touches: HashMap<u64, Vec2>,
    previous_pinch: Option<f32>,
    touch_start: Option<Vec2>,
    touch_moved: bool,
    paint_stroke: bool,
}

fn draw_workspace_grid() {
    let minor = Color::from_rgba(54, 61, 70, 255);
    let major = Color::from_rgba(76, 85, 96, 255);
    let axis_x = Color::from_rgba(190, 75, 75, 255);
    let axis_z = Color::from_rgba(75, 130, 205, 255);

    for i in -GRID_EXTENT..=GRID_EXTENT {
        let p = i as f32 * GRID_STEP;
        let color = if i == 0 { major } else if i % 5 == 0 { major } else { minor };
        draw_line_3d(
            Vec3::new(p, 0.0, -GRID_EXTENT as f32),
            Vec3::new(p, 0.0, GRID_EXTENT as f32),
            color,
        );
        draw_line_3d(
            Vec3::new(-GRID_EXTENT as f32, 0.0, p),
            Vec3::new(GRID_EXTENT as f32, 0.0, p),
            color,
        );
    }

    draw_line_3d(
        Vec3::new(-GRID_EXTENT as f32, 0.006, 0.0),
        Vec3::new(GRID_EXTENT as f32, 0.006, 0.0),
        axis_x,
    );
    draw_line_3d(
        Vec3::new(0.0, 0.006, -GRID_EXTENT as f32),
        Vec3::new(0.0, 0.006, GRID_EXTENT as f32),
        axis_z,
    );
    draw_line_3d(Vec3::ZERO, Vec3::Y * 2.0, GREEN);
}

fn screen_ray(camera: OrbitCamera, screen: Vec2) -> (Vec3, Vec3) {
    let width = screen_width().max(1.0);
    let height = screen_height().max(1.0);
    let aspect = width / height;
    let tangent = (45.0_f32.to_radians() * 0.5).tan();

    let forward = (camera.target - camera.position()).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward).normalize();
    let ndc_x = (2.0 * screen.x / width - 1.0) * aspect * tangent;
    let ndc_y = (1.0 - 2.0 * screen.y / height) * tangent;
    let direction = (forward + right * ndc_x + up * ndc_y).normalize();
    (camera.position(), direction)
}

fn ray_hits_default_cube(camera: OrbitCamera, screen: Vec2) -> bool {
    let (origin, direction) = screen_ray(camera, screen);
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        let o = origin[axis];
        let d = direction[axis];
        if d.abs() < 1e-6 {
            if o < -CUBE_HALF || o > CUBE_HALF {
                return false;
            }
            continue;
        }
        let mut a = (-CUBE_HALF - o) / d;
        let mut b = (CUBE_HALF - o) / d;
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        near = near.max(a);
        far = far.min(b);
        if near > far {
            return false;
        }
    }
    far >= 0.0
}


fn project_world(camera: OrbitCamera, point: Vec3) -> Option<Vec2> {
    let forward = (camera.target - camera.position()).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward).normalize();
    let relative = point - camera.position();
    let depth = relative.dot(forward);
    if depth <= 0.05 { return None; }
    let tangent = (45.0_f32.to_radians() * 0.5).tan();
    let aspect = screen_width() / screen_height().max(1.0);
    let nx = relative.dot(right) / (depth * tangent * aspect);
    let ny = relative.dot(up) / (depth * tangent);
    Some(vec2((nx + 1.0) * 0.5 * screen_width(), (1.0 - ny) * 0.5 * screen_height()))
}

fn gizmo_axis_screen(camera: OrbitCamera, origin: Vec3, axis: usize) -> Option<(Vec2, Vec2)> {
    let start = project_world(camera, origin)?;
    let mut direction = Vec3::ZERO;
    direction[axis] = 1.5;
    let end = project_world(camera, origin + direction)?;
    Some((start, end))
}

fn hit_transform_gizmo(camera: OrbitCamera, origin: Vec3, mouse: Vec2) -> Option<(usize, Vec2)> {
    for axis in 0..3 {
        if let Some((start, end)) = gizmo_axis_screen(camera, origin, axis) {
            let segment = end - start;
            let length_sq = segment.length_squared();
            if length_sq < 25.0 { continue; }
            let t = ((mouse - start).dot(segment) / length_sq).clamp(0.0, 1.0);
            let closest = start + segment * t;
            if mouse.distance(closest) <= 13.0 && t > 0.12 {
                return Some((axis, segment.normalize()));
            }
        }
    }
    None
}

fn draw_transform_gizmo(camera: OrbitCamera, origin: Vec3) {
    let colors = [Color::from_rgba(235, 75, 75, 255), Color::from_rgba(90, 210, 120, 255), Color::from_rgba(85, 150, 245, 255)];
    let labels = ["X", "Y", "Z"];
    if let Some(center) = project_world(camera, origin) {
        draw_circle(center.x, center.y, 4.5, WHITE);
        for axis in 0..3 {
            if let Some((start, end)) = gizmo_axis_screen(camera, origin, axis) {
                draw_line(start.x, start.y, end.x, end.y, 4.0, colors[axis]);
                draw_circle(end.x, end.y, 6.0, colors[axis]);
                draw_text(labels[axis], end.x + 7.0, end.y - 7.0, 16.0, colors[axis]);
            }
        }
    }
}

fn push_undo(history: &mut Vec<Vec<ModelingMesh>>, objects: &[ModelingMesh]) {
    history.push(objects.to_vec());
    if history.len() > 100 { history.remove(0); }
}

fn append_numeric_input(input: &mut String) {
    let keys = [
        (KeyCode::Key0, '0'), (KeyCode::Key1, '1'), (KeyCode::Key2, '2'),
        (KeyCode::Key3, '3'), (KeyCode::Key4, '4'), (KeyCode::Key5, '5'),
        (KeyCode::Key6, '6'), (KeyCode::Key7, '7'), (KeyCode::Key8, '8'),
        (KeyCode::Key9, '9'),
    ];
    for (key, character) in keys {
        if is_key_pressed(key) && input.len() < 16 { input.push(character); }
    }
    if is_key_pressed(KeyCode::Period) && !input.contains('.') && input.len() < 16 {
        input.push('.');
    }
    if is_key_pressed(KeyCode::Minus) && input.is_empty() { input.push('-'); }
    if is_key_pressed(KeyCode::Backspace) { input.pop(); }
}

fn draw_numeric_entry(input: &str, axis: usize, tool: Tool) {
    let axis_name = ["X", "Y", "Z"][axis];
    let operation = match tool {
        Tool::Move => "Move",
        Tool::Rotate => "Rotate (degrees)",
        Tool::Scale => "Scale",
        Tool::Select => "Transform",
    };
    let width = 270.0;
    let x = (screen_width() - width) * 0.5;
    let y = screen_height() - 92.0;
    draw_rectangle(x, y, width, 54.0, Color::from_rgba(25, 28, 34, 245));
    draw_rectangle_lines(x, y, width, 54.0, 1.5, Color::from_rgba(224, 139, 78, 255));
    draw_text(&format!("{}  |  {} axis", operation, axis_name), x + 12.0, y + 19.0, 13.0, LIGHTGRAY);
    draw_text(&format!("{}_", input), x + 12.0, y + 42.0, 17.0, WHITE);
}

fn draw_hud(selected: bool) {
    let panel = Color::from_rgba(20, 23, 28, 235);
    draw_rectangle(12.0, 12.0, 188.0, 58.0, panel);
    draw_text("MAVERICK-8C", 24.0, 35.0, 18.0, Color::from_rgba(235, 239, 244, 255));
    draw_text("3D VIEWPORT  /  OBJECT MODE", 24.0, 55.0, 10.0, GRAY);

    let status = if selected { "Cube selected" } else { "No object selected" };
    let status_width = measure_text(status, None, 14, 1.0).width;
    draw_rectangle(
        screen_width() - status_width - 42.0,
        16.0,
        status_width + 28.0,
        30.0,
        panel,
    );
    draw_circle(screen_width() - status_width - 28.0, 31.0, 3.0, if selected { ORANGE } else { GRAY });
    draw_text(status, screen_width() - status_width - 17.0, 36.0, 14.0, LIGHTGRAY);

    let hint = if cfg!(target_os = "android") {
        "1 finger: orbit     2 fingers: pan / pinch to zoom     Tap: select"
    } else {
        "Drag: orbit     Right-drag: pan     Scroll: zoom     Click: select"
    };
    let hint_size = 14;
    let hint_width = measure_text(hint, None, hint_size, 1.0).width;
    draw_rectangle(
        (screen_width() - hint_width - 28.0) * 0.5,
        screen_height() - 42.0,
        hint_width + 28.0,
        28.0,
        panel,
    );
    draw_text(
        hint,
        (screen_width() - hint_width) * 0.5,
        screen_height() - 23.0,
        hint_size as f32,
        LIGHTGRAY,
    );
}

fn handle_desktop_input(camera: &mut OrbitCamera, state: &mut InputState, selected: &mut bool, edit_mode: bool, armature_edit_mode: bool, pose_mode: bool, weight_paint_mode: bool, model: &mut ModelingMesh) {
    let (mouse_x, mouse_y) = mouse_position();
    let mouse = Vec2::new(mouse_x, mouse_y);
    if is_mouse_button_pressed(MouseButton::Left) {
        state.mouse_dragging = true;
        state.paint_stroke = false;
        state.previous_mouse = mouse;
        if weight_paint_mode {
            let (origin, direction) = screen_ray(*camera, mouse);
            let active_bone = model.selected_bone;
            if !model.pick_bone(origin, direction) {
                model.selected_bone = active_bone;
                state.paint_stroke = true;
                model.paint_weight_ray(origin, direction, 0.55, 0.28, is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift));
            }
        } else if armature_edit_mode || pose_mode { let (origin, direction) = screen_ray(*camera, mouse); model.pick_bone(origin, direction); }
        else if edit_mode { let (origin, direction) = screen_ray(*camera, mouse); model.pick_component(origin, direction); }
        if ray_hits_default_cube(*camera, mouse) {
            *selected = true;
        } else {
            *selected = false;
        }
    }
    if is_mouse_button_down(MouseButton::Left) && weight_paint_mode && state.paint_stroke {
        let (origin, direction) = screen_ray(*camera, mouse);
        model.paint_weight_ray(origin, direction, 0.55, 0.18, is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift));
    }
    if is_mouse_button_down(MouseButton::Left) && state.mouse_dragging && !weight_paint_mode {
        let delta = mouse - state.previous_mouse;
        if delta.length_squared() > 0.0 { camera.orbit(delta); }
        state.previous_mouse = mouse;
    }
    if is_mouse_button_released(MouseButton::Left) {
        state.mouse_dragging = false;
        state.paint_stroke = false;
    }

    if is_mouse_button_pressed(MouseButton::Right) {
        state.previous_mouse = mouse;
    }
    if is_mouse_button_down(MouseButton::Right) {
        let delta = mouse - state.previous_mouse;
        camera.pan(delta);
        state.previous_mouse = mouse;
    }
    let (_, wheel_y) = mouse_wheel();
    if wheel_y != 0.0 {
        camera.zoom(wheel_y * 90.0);
    }
}

fn handle_touch_input(camera: &mut OrbitCamera, state: &mut InputState, selected: &mut bool, edit_mode: bool, armature_edit_mode: bool, pose_mode: bool, weight_paint_mode: bool, model: &mut ModelingMesh) {
    let touches = touches();
    let mut current = HashMap::new();
    for touch in &touches {
        current.insert(touch.id, touch.position);
        if touch.phase == TouchPhase::Started {
            state.touch_start = Some(touch.position);
            state.touch_moved = false;
        }
    }

    if current.len() == 1 {
        let (&id, &position) = current.iter().next().unwrap();
        if let Some(previous) = state.touches.get(&id) {
            let delta = position - *previous;
            if delta.length_squared() > 1.0 {
                camera.orbit(delta);
                state.touch_moved = true;
            }
        }
        state.previous_pinch = None;
    } else if current.len() >= 2 {
        let mut positions = current.values();
        let a = *positions.next().unwrap();
        let b = *positions.next().unwrap();
        let midpoint = (a + b) * 0.5;
        let distance = a.distance(b);

        if let Some(previous_distance) = state.previous_pinch {
            camera.zoom((previous_distance - distance) * 2.0);
        }
        if let Some((&first_id, _)) = current.iter().next() {
            if let Some(previous_midpoint) = state.touches.get(&first_id) {
                camera.pan(midpoint - *previous_midpoint);
            }
        }
        state.previous_pinch = Some(distance);
        state.touch_moved = true;
    } else {
        state.previous_pinch = None;
    }

    for touch in &touches {
        if touch.phase == TouchPhase::Ended {
            if !state.touch_moved {
                if weight_paint_mode {
                    let (origin, direction) = screen_ray(*camera, touch.position);
                    let active_bone = model.selected_bone;
                    if !model.pick_bone(origin, direction) {
                        model.selected_bone = active_bone;
                        model.paint_weight_ray(origin, direction, 0.55, 0.35, false);
                    }
                } else if armature_edit_mode || pose_mode {
                    let (origin, direction) = screen_ray(*camera, touch.position);
                    model.pick_bone(origin, direction);
                } else if edit_mode {
                    let (origin, direction) = screen_ray(*camera, touch.position);
                    model.pick_component(origin, direction);
                } else {
                    *selected = ray_hits_default_cube(*camera, touch.position);
                }
            }
            state.touch_start = None;
        }
    }
    state.touches = current;
}

#[macroquad::main("Maverick-8C")]
async fn main() {
    let mut camera = OrbitCamera::default();
    let mut input = InputState::default();
    let mut cube_selected = true;
    let mut workspace_ui = WorkspaceUi::default();
    let mut objects = vec![ModelingMesh::default()];
    let mut selected_object = 0usize;
    let mut transform_axis = 0usize;
    let mut numeric_entry = String::new();
    let mut undo_history: Vec<Vec<ModelingMesh>> = Vec::new();
    let mut redo_history: Vec<Vec<ModelingMesh>> = Vec::new();
    let mut gizmo_drag: Option<(usize, Vec2, Vec2)> = None;
    let mut add_menu_open = false;
    let mut inset_active = false;
    let mut inset_amount = 0.15;
    let mut project_status = String::from("Unsaved project");
    let mut file_browser = file_browser::FileBrowser::default();
    let mcp_queue = mcp::ModelingCommandQueue::default();
    let mcp_scene = mcp::McpSceneSnapshot::default();
    let mut mcp_server: Option<mcp_http::McpLanServer> = None;

    loop {
        // MCP requests are queued by the transport and applied only on this render thread.
        for queued in mcp_queue.drain() {
            let applied = match queued.command {
                mcp::ModelingCommand::AddPrimitive { kind } => {
                    if objects.len() >= 10_000 { false } else {
                    let mut object = ModelingMesh::default();
                    object.vertices.clear();
                    object.faces.clear();
                    let primitive = match kind {
                        mcp::PrimitiveKind::Cube => 1,
                        mcp::PrimitiveKind::Plane => 2,
                        mcp::PrimitiveKind::UvSphere => 3,
                    };
                    object.append_primitive(primitive);
                    object.location = vec3(objects.len() as f32 * 2.5, 0.0, 0.0);
                    push_undo(&mut undo_history, &objects);
                    redo_history.clear();
                    objects.push(object);
                    selected_object = objects.len() - 1;
                    cube_selected = true;
                    true
                    }
                }
                mcp::ModelingCommand::CreateMesh { vertices, faces } => {
                    if vertices.is_empty() || faces.is_empty() || objects.len() >= 10_000 {
                        false
                    } else {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        let mut object = ModelingMesh::default();
                        object.vertices = vertices.into_iter().map(|point| vec3(point[0], point[1], point[2])).collect();
                        object.faces = faces;
                        object.selected_face = 0;
                        object.location = vec3(objects.len() as f32 * 2.5, 0.0, 0.0);
                        object.vertex_weights.clear();
                        objects.push(object);
                        selected_object = objects.len() - 1;
                        workspace_ui.selected_object = selected_object;
                        cube_selected = true;
                        true
                    }
                }
                mcp::ModelingCommand::DuplicateObject { object_index } => {
                    if object_index >= objects.len() || objects.len() >= 10_000 { false } else {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        let mut duplicate = objects[object_index].clone();
                        duplicate.location.x += 1.5;
                        objects.push(duplicate);
                        selected_object = objects.len() - 1;
                        workspace_ui.selected_object = selected_object;
                        cube_selected = true;
                        true
                    }
                }
                mcp::ModelingCommand::DeleteObject { object_index } => {
                    if object_index >= objects.len() || objects.len() <= 1 { false } else {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        objects.remove(object_index);
                        if selected_object > object_index {
                            selected_object -= 1;
                        } else if selected_object == object_index {
                            selected_object = object_index.min(objects.len() - 1);
                        }
                        workspace_ui.selected_object = selected_object;
                        cube_selected = true;
                        true
                    }
                }
                mcp::ModelingCommand::SelectFace { object_index, face_index } => {
                    if let Some(object) = objects.get_mut(object_index) {
                        if face_index < object.faces.len() {
                            object.selected_face = face_index;
                            selected_object = object_index;
                            workspace_ui.selected_object = selected_object;
                            true
                        } else { false }
                    } else { false }
                }
                mcp::ModelingCommand::CreateHumanoidArmature { object_index } => {
                    if object_index < objects.len() {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        objects[object_index].add_humanoid_armature();
                        true
                    } else { false }
                }
                mcp::ModelingCommand::AutoWeightMesh { object_index } => {
                    if object_index < objects.len() {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        objects[object_index].auto_weights();
                        true
                    } else { false }
                }
                mcp::ModelingCommand::TransformObject { object_index, axis, operation, amount } => {
                    if object_index >= objects.len() { false } else {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        match operation {
                            mcp::TransformOperation::Translate => objects[object_index].translate(axis, amount),
                            mcp::TransformOperation::Rotate => objects[object_index].rotate(axis, amount),
                            mcp::TransformOperation::Scale => objects[object_index].scale_axis(axis, amount),
                        }
                        true
                    }
                }
                mcp::ModelingCommand::ExtrudeSelectedFace { object_index, distance } => {
                    if object_index >= objects.len() { false } else {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        objects[object_index].extrude_selected_face(distance);
                        true
                    }
                }
            };
            project_status = if applied {
                format!("AI modeling command #{} applied", queued.id)
            } else {
                format!("AI modeling command #{} rejected: object index out of range", queued.id)
            };
        }

        mcp_scene.replace(objects.iter().enumerate().map(|(object_index, object)| mcp::SceneObjectInfo {
            object_index,
            vertex_count: object.vertices.len(),
            face_count: object.faces.len(),
            bone_count: object.bones.len(),
            selected_face: object.selected_face,
        }).collect());

        clear_background(Color::from_rgba(29, 33, 39, 255));

        workspace_ui.object_count = objects.len();
        workspace_ui.modifier_summary = objects.get(selected_object).map(|object| object.modifiers.iter().map(|modifier| modifier.label()).collect()).unwrap_or_default();
        workspace_ui.selected_object = selected_object;
        let control_for_file = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        if !file_browser.active && control_for_file && is_key_pressed(KeyCode::I) {
            if cfg!(target_os = "android") {
                if !android_saf::open_document() { project_status = String::from("Android document picker is unavailable."); }
            } else {
                file_browser.open(file_browser::BrowserMode::Import);
            }
        } else if !file_browser.active && control_for_file && is_key_pressed(KeyCode::E) {
            if cfg!(target_os = "android") {
                match file_browser::export_mesh_bytes(&objects, "model.obj") {
                    Ok(bytes) => {
                        if !android_saf::create_document(bytes, "model.obj", "application/octet-stream") {
                            project_status = String::from("Android export picker is unavailable.");
                        }
                    }
                    Err(error) => project_status = error,
                }
            } else {
                file_browser.open(file_browser::BrowserMode::Export);
            }
        }
        let mut ui_consumed_input = if file_browser.active {
            file_browser.handle_input(&mut objects, &mut selected_object)
        } else {
            workspace_ui.handle_input()
        };
        if let Some(copy_kind) = workspace_ui.mcp_copy_requested.take() {
            let value = match copy_kind {
                1 => workspace_ui.mcp_endpoint.clone(),
                2 => workspace_ui.mcp_pairing_token.clone(),
                3 => workspace_ui.mcp_config_json.clone(),
                _ => String::new(),
            };
            if value.is_empty() {
                project_status = String::from("Start the local MCP server before copying connection details.");
            } else if android_saf::copy_to_clipboard(&value) {
                project_status = String::from("MCP connection details copied to clipboard.");
            } else {
                project_status = String::from("Clipboard is unavailable on this platform.");
            }
            ui_consumed_input = true;
        }
        if let Some(server) = mcp_server.as_ref() {
            server.set_allow_edits(workspace_ui.mcp_allow_edits);
        }
        if workspace_ui.mcp_toggle_requested {
            workspace_ui.mcp_toggle_requested = false;
            if let Some(mut server) = mcp_server.take() {
                server.stop();
                workspace_ui.mcp_server_enabled = false;
                workspace_ui.mcp_endpoint.clear();
                workspace_ui.mcp_pairing_token.clear();
                workspace_ui.mcp_config_json.clear();
                workspace_ui.mcp_qr_visible = false;
                workspace_ui.mcp_status = String::from("Offline");
            } else {
                match mcp_http::McpLanServer::start(mcp_queue.clone(), mcp_scene.clone(), workspace_ui.mcp_allow_edits) {
                    Ok(server) => {
                        workspace_ui.mcp_endpoint = server.endpoint.clone();
                        workspace_ui.mcp_pairing_token = server.pairing_token.clone();
                        workspace_ui.mcp_config_json = serde_json::json!({
                            "mcpServers": {
                                "maverick-8c": {
                                    "type": "http",
                                    "url": server.endpoint,
                                    "headers": {
                                        "Authorization": format!("Bearer {}", server.pairing_token)
                                    }
                                }
                            }
                        }).to_string();
                        workspace_ui.mcp_qr_visible = false;
                        workspace_ui.mcp_status = String::from(if workspace_ui.mcp_allow_edits { "Listening — editing enabled" } else { "Listening — read-only" });
                        workspace_ui.mcp_server_enabled = true;
                        mcp_server = Some(server);
                    }
                    Err(error) => {
                        workspace_ui.mcp_status = format!("Start failed: {}", error);
                        workspace_ui.mcp_server_enabled = false;
                    }
                }
            }
            ui_consumed_input = true;
        }
        if let Some(request) = workspace_ui.file_request.take() {
            match request {
                1 | 4 => {
                    if cfg!(target_os = "android") {
                        if !android_saf::open_document() { project_status = String::from("Android document picker is unavailable."); }
                    } else if request == 1 {
                        file_browser.open(file_browser::BrowserMode::Import);
                    } else {
                        match macroquad::file::load_file(PROJECT_PATH).await {
                            Ok(bytes) => match project::decode(&bytes) {
                                Ok((loaded_objects, loaded_selection)) => {
                                    objects = loaded_objects;
                                    selected_object = loaded_selection;
                                    workspace_ui.selected_object = selected_object;
                                    cube_selected = true;
                                    undo_history.clear();
                                    redo_history.clear();
                                    project_status = format!("Opened {}", PROJECT_PATH);
                                }
                                Err(error) => project_status = format!("Open failed: {}", error),
                            },
                            Err(error) => project_status = format!("Open failed: {}", error),
                        }
                    }
                }
                2 => {
                    if cfg!(target_os = "android") {
                        match file_browser::export_mesh_bytes(&objects, "model.obj") {
                            Ok(bytes) => {
                                if !android_saf::create_document(bytes, "model.obj", "application/octet-stream") {
                                    project_status = String::from("Android export picker is unavailable.");
                                }
                            }
                            Err(error) => project_status = error,
                        }
                    } else {
                        file_browser.open(file_browser::BrowserMode::Export);
                    }
                }
                3 => {
                    match project::encode(&objects, selected_object) {
                        Ok(bytes) if cfg!(target_os = "android") => {
                            if !android_saf::create_document(bytes, "untitled.mavz", "application/json") {
                                project_status = String::from("Android save picker is unavailable.");
                            }
                        }
                        Ok(bytes) => match std::fs::write(PROJECT_PATH, &bytes) {
                            Ok(()) => project_status = format!("Saved {}", PROJECT_PATH),
                            Err(error) => project_status = format!("Save failed: {}", error),
                        },
                        Err(error) => project_status = format!("Save failed: {}", error),
                    }
                }
                5 => add_menu_open = true,
                6 => {
                    let has_armature = objects.get(selected_object).map_or(false, |object| !object.bones.is_empty());
                    if has_armature {
                        workspace_ui.armature_edit_mode = !workspace_ui.armature_edit_mode;
                        workspace_ui.edit_mode = false;
                        project_status = if workspace_ui.armature_edit_mode { "Armature Edit Mode — tap a bone, then Extrude or Delete Bone." } else { "Armature Edit Mode closed." }.into();
                    } else {
                        project_status = String::from("Add a humanoid armature before entering Armature Edit Mode.");
                    }
                }
                7 => {
                    if workspace_ui.armature_edit_mode {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        if !objects[selected_object].extrude_selected_bone() { undo_history.pop(); }
                        else { project_status = String::from("Connected child bone created."); }
                    }
                }
                8 => {
                    if workspace_ui.armature_edit_mode {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        if !objects[selected_object].delete_selected_bone() { undo_history.pop(); }
                        else { project_status = String::from("Selected bone deleted; child hierarchy reconnected."); }
                    }
                }
                9 => {
                    let has_armature = objects.get(selected_object).map_or(false, |object| !object.bones.is_empty());
                    if has_armature {
                        workspace_ui.pose_mode = !workspace_ui.pose_mode;
                        workspace_ui.armature_edit_mode = false;
                        workspace_ui.edit_mode = false;
                        project_status = if workspace_ui.pose_mode { "Pose Mode — select a bone, then rotate with ← / → or the on-screen controls." } else { "Pose Mode closed." }.into();
                    } else { project_status = String::from("Add an armature before entering Pose Mode."); }
                }
                10 | 11 => {
                    if workspace_ui.pose_mode {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        let amount = if request == 10 { -0.08726646 } else { 0.08726646 };
                        if !objects[selected_object].rotate_selected_bone(amount) { undo_history.pop(); }
                    }
                }
                12 => {
                    let has_armature = objects.get(selected_object).map_or(false, |object| !object.bones.is_empty());
                    if has_armature {
                        workspace_ui.weight_paint_mode = !workspace_ui.weight_paint_mode;
                        workspace_ui.pose_mode = false;
                        workspace_ui.armature_edit_mode = false;
                        workspace_ui.edit_mode = false;
                        project_status = if workspace_ui.weight_paint_mode { "Weight Paint — select a bone, then drag on the mesh. Hold Shift to erase." } else { "Weight Paint closed." }.into();
                    } else { project_status = String::from("Add an armature before entering Weight Paint."); }
                }
                _ => {}
            }
            ui_consumed_input = true;
        }

        if cfg!(target_os = "android") {
            if let Some(result) = android_saf::take_import_result() {
                match result {
                    Ok((bytes, display_name)) if display_name.to_ascii_lowercase().ends_with(".mavz") => {
                        match project::decode(&bytes) {
                            Ok((loaded_objects, loaded_selection)) => {
                                objects = loaded_objects;
                                selected_object = loaded_selection;
                                workspace_ui.selected_object = selected_object;
                                cube_selected = true;
                                undo_history.clear();
                                redo_history.clear();
                                project_status = format!("Opened project {}", display_name);
                            }
                            Err(error) => project_status = format!("Open failed: {}", error),
                        }
                    }
                    Ok((bytes, display_name)) => match file_browser::import_mesh_bytes(&bytes, &display_name) {
                        Ok(mut imported) if !imported.is_empty() => {
                            let count = imported.len();
                            objects.append(&mut imported);
                            selected_object = objects.len().saturating_sub(count);
                            workspace_ui.selected_object = selected_object;
                            cube_selected = true;
                            project_status = format!("Imported {} mesh object(s) from {}", count, display_name);
                        }
                        Ok(_) => project_status = String::from("The selected file contains no mesh objects."),
                        Err(error) => project_status = error,
                    },
                    Err(error) => project_status = format!("Import failed: {}", error),
                }
            }
            if let Some(result) = android_saf::take_export_result() {
                project_status = match result {
                    Ok(name) => format!("Exported {}", name),
                    Err(error) => format!("Export failed: {}", error),
                };
            }
        }
        if workspace_ui.selected_object < objects.len() && !file_browser.active {
            selected_object = workspace_ui.selected_object;
        } else {
            workspace_ui.selected_object = selected_object;
        }
        let control_down = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let shift_down = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let alt_down = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
if control_down && shift_down && is_key_pressed(KeyCode::S) {
            match project::encode(&objects, selected_object) {
                Ok(bytes) if cfg!(target_os = "android") => {
                    if !android_saf::create_document(bytes, "untitled.mavz", "application/json") {
                        project_status = String::from("Android save picker is unavailable.");
                    }
                }
                Ok(bytes) => match std::fs::write(PROJECT_PATH, &bytes) {
                    Ok(()) => project_status = format!("Saved {}", PROJECT_PATH),
                    Err(error) => project_status = format!("Save failed: {}", error),
                },
                Err(error) => project_status = format!("Save failed: {}", error),
            }
        } else if control_down && is_key_pressed(KeyCode::O) {
            if cfg!(target_os = "android") {
                if !android_saf::open_document() { project_status = String::from("Android document picker is unavailable."); }
            } else {
                match macroquad::file::load_file(PROJECT_PATH).await {
                    Ok(bytes) => match project::decode(&bytes) {
                        Ok((loaded_objects, loaded_selection)) => {
                            objects = loaded_objects;
                            selected_object = loaded_selection;
                            workspace_ui.selected_object = selected_object;
                            cube_selected = true;
                            undo_history.clear();
                            redo_history.clear();
                            project_status = format!("Opened {}", PROJECT_PATH);
                        }
                        Err(error) => project_status = format!("Open failed: {}", error),
                    },
                    Err(error) => project_status = format!("Open failed: {}", error),
                }
            }
        } else if control_down && is_key_pressed(KeyCode::Z) {
            if let Some(previous) = undo_history.pop() {
                redo_history.push(objects.clone());
                objects = previous;
                selected_object = selected_object.min(objects.len().saturating_sub(1));
            }
        } else if control_down && is_key_pressed(KeyCode::Y) {
            if let Some(next) = redo_history.pop() {
                push_undo(&mut undo_history, &objects);
                objects = next;
                selected_object = selected_object.min(objects.len().saturating_sub(1));
            }
        } else if !ui_consumed_input && control_down && is_key_pressed(KeyCode::Tab) {
            let has_armature = objects.get(selected_object).map_or(false, |object| !object.bones.is_empty());
            if has_armature {
                workspace_ui.armature_edit_mode = !workspace_ui.armature_edit_mode;
                workspace_ui.edit_mode = false;
                project_status = if workspace_ui.armature_edit_mode { "Armature Edit Mode enabled".into() } else { "Armature Edit Mode disabled".into() };
            } else {
                project_status = String::from("Add an armature first (Shift+A → 4).");
            }
        } else if !ui_consumed_input && workspace_ui.armature_edit_mode && is_key_pressed(KeyCode::E) {
            push_undo(&mut undo_history, &objects);
            redo_history.clear();
            if !objects[selected_object].extrude_selected_bone() { undo_history.pop(); }
            else { project_status = String::from("Connected child bone created."); }
        } else if !ui_consumed_input && workspace_ui.armature_edit_mode && is_key_pressed(KeyCode::Delete) {
            push_undo(&mut undo_history, &objects);
            redo_history.clear();
            if !objects[selected_object].delete_selected_bone() { undo_history.pop(); }
            else { project_status = String::from("Selected bone deleted."); }
        } else if !ui_consumed_input && workspace_ui.pose_mode && (is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Right)) {
            push_undo(&mut undo_history, &objects);
            redo_history.clear();
            let amount = if is_key_pressed(KeyCode::Left) { -0.08726646 } else { 0.08726646 };
            if !objects[selected_object].rotate_selected_bone(amount) { undo_history.pop(); }
        } else if !ui_consumed_input && is_key_down(KeyCode::LeftShift) && is_key_pressed(KeyCode::A) {
            add_menu_open = true;
        } else if !ui_consumed_input && add_menu_open {
            let primitive = if is_key_pressed(KeyCode::Key1) { Some(1) }
                else if is_key_pressed(KeyCode::Key2) { Some(2) }
                else if is_key_pressed(KeyCode::Key3) { Some(3) }
                else { None };
            let mut add_choice = None;
            if is_mouse_button_pressed(MouseButton::Left) {
                let (x, y) = mouse_position();
                if x >= 24.0 && x <= 284.0 && y >= 164.0 && y <= 276.0 {
                    add_choice = Some(((y - 164.0) / 28.0).floor() as u8 + 1);
                }
            } else {
                for touch in touches() {
                    if touch.phase == TouchPhase::Started && touch.position.x >= 24.0
                        && touch.position.x <= 284.0 && touch.position.y >= 164.0
                        && touch.position.y <= 276.0 {
                        add_choice = Some(((touch.position.y - 164.0) / 28.0).floor() as u8 + 1);
                        break;
                    }
                }
            }
            let add_armature = is_key_pressed(KeyCode::Key4) || add_choice == Some(4);
            let primitive = if add_choice.is_some() { add_choice.filter(|kind| *kind <= 3) } else { primitive };
            if add_armature {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].add_humanoid_armature();
                workspace_ui.edit_mode = false;
                add_menu_open = false;
                project_status = String::from("Humanoid armature added — bone posing and skinning are next.");
            } else if let Some(kind) = primitive {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                if workspace_ui.edit_mode {
                    objects[selected_object].append_primitive(kind);
                } else {
                    let mut object = ModelingMesh::default();
                    object.vertices.clear();
                    object.faces.clear();
                    object.append_primitive(kind);
                    object.location = vec3(objects.len() as f32 * 2.5, 0.0, 0.0);
                    objects.push(object);
                    selected_object = objects.len() - 1;
                    workspace_ui.selected_object = selected_object;
                }
                cube_selected = true;
                add_menu_open = false;
            } else if is_key_pressed(KeyCode::Escape)
                || (is_mouse_button_pressed(MouseButton::Left) && add_choice.is_none()) {
                add_menu_open = false;
            }
        } else if !ui_consumed_input && is_key_down(KeyCode::LeftShift) && is_key_pressed(KeyCode::D) {
            push_undo(&mut undo_history, &objects);
            redo_history.clear();
            let mut duplicate = objects[selected_object].clone();
            duplicate.location.x += 2.5;
            objects.push(duplicate);
            selected_object = objects.len() - 1;
            cube_selected = true;
        } else if !ui_consumed_input && is_key_pressed(KeyCode::Delete) && objects.len() > 1 {
            push_undo(&mut undo_history, &objects);
            redo_history.clear();
            objects.remove(selected_object);
            selected_object = selected_object.min(objects.len() - 1);
            cube_selected = true;
        } else if !ui_consumed_input && workspace_ui.edit_mode && control_down && is_key_pressed(KeyCode::R) && !add_menu_open {
            if objects[selected_object].selected_edge.is_some() {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                if !objects[selected_object].loop_cut_selected_edge() {
                    undo_history.pop();
                }
            }
        } else if !ui_consumed_input && workspace_ui.edit_mode && is_key_pressed(KeyCode::I) && !add_menu_open {
            inset_active = true;
            inset_amount = 0.15;
        } else if !ui_consumed_input && inset_active {
            if is_key_pressed(KeyCode::Escape) {
                inset_active = false;
            } else if is_key_pressed(KeyCode::Enter) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].inset_selected_face(inset_amount);
                inset_active = false;
            } else {
                let adjustment = if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Right) { 0.025 }
                    else if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::Left) { -0.025 }
                    else { 0.0 };
                if adjustment != 0.0 {
                    inset_amount = (inset_amount + adjustment).clamp(0.01, 0.95);
                }
            }
        } else if !ui_consumed_input {
            let modifier_control = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            let modifier_shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            let modifier_alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
            if !workspace_ui.edit_mode && modifier_control && modifier_shift
                && (is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Down))
                && objects[selected_object].modifiers.iter().any(|modifier| matches!(modifier, modeling::Modifier::Bevel { .. })) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                let delta = if is_key_pressed(KeyCode::Up) { 0.02 } else { -0.02 };
                objects[selected_object].adjust_bevel_width(delta);
            }
            if !workspace_ui.edit_mode && modifier_control && modifier_shift && is_key_pressed(KeyCode::V) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].toggle_bevel();
            } else if !workspace_ui.edit_mode && modifier_control && modifier_alt && is_key_pressed(KeyCode::V) {
                if objects[selected_object].modifiers.iter().any(|modifier| matches!(modifier, modeling::Modifier::Bevel { .. })) {
                    push_undo(&mut undo_history, &objects);
                    redo_history.clear();
                    objects[selected_object].cycle_bevel_segments();
                }
            }
            if !workspace_ui.edit_mode && modifier_control && is_key_pressed(KeyCode::B) && objects.len() > 1 {
                let operand_index = (selected_object + 1) % objects.len();
                let operation = if modifier_alt { BooleanOperation::Intersect }
                    else if modifier_shift { BooleanOperation::Difference }
                    else { BooleanOperation::Union };
                let operand = objects[operand_index].clone();
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].add_boolean_modifier(operation, &operand);
            }
            if !workspace_ui.edit_mode && is_key_down(KeyCode::LeftShift) && is_key_pressed(KeyCode::M) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].toggle_mirror_x();
            }
            if !workspace_ui.edit_mode && modifier_control && is_key_pressed(KeyCode::Key1) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].toggle_subdivision(1);
            }
            if !workspace_ui.edit_mode && modifier_control && is_key_pressed(KeyCode::Key2) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].toggle_subdivision(2);
            }
            if is_key_pressed(KeyCode::Key1) && !modifier_control { objects[selected_object].component_mode = ComponentMode::Vertex; }
            if is_key_pressed(KeyCode::Key2) && !modifier_control { objects[selected_object].component_mode = ComponentMode::Edge; }
            if is_key_pressed(KeyCode::Key3) && !modifier_control { objects[selected_object].component_mode = ComponentMode::Face; }
            if is_key_pressed(KeyCode::X) { transform_axis = 0; }
            if is_key_pressed(KeyCode::Y) { transform_axis = 1; }
            if is_key_pressed(KeyCode::Z) { transform_axis = 2; }
            if !workspace_ui.edit_mode && cube_selected {
                append_numeric_input(&mut numeric_entry);
                if is_key_pressed(KeyCode::Enter) && !numeric_entry.is_empty() {
                    if let Ok(value) = numeric_entry.parse::<f32>() {
                        if value.is_finite() {
                            push_undo(&mut undo_history, &objects);
                            redo_history.clear();
                            match workspace_ui.active_tool {
                                Tool::Move => objects[selected_object].translate(transform_axis, value),
                                Tool::Rotate => objects[selected_object].rotate(transform_axis, value.to_radians()),
                                Tool::Scale => objects[selected_object].scale_axis(transform_axis, value),
                                Tool::Select => {}
                            }
                        }
                    }
                    numeric_entry.clear();
                }
                if is_key_pressed(KeyCode::Escape) { numeric_entry.clear(); }
            }
            if workspace_ui.edit_mode && !workspace_ui.armature_edit_mode && is_key_pressed(KeyCode::E) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                objects[selected_object].extrude_selected_face(1.0);
            }
            let step = if is_key_down(KeyCode::LeftShift) { 0.1 } else { 0.02 };
            let positive = is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::Up);
            let negative = is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Down);
            let direction = (if positive { 1.0 } else { 0.0 }) - (if negative { 1.0 } else { 0.0 });
            if direction != 0.0 && !(modifier_control && modifier_shift) {
                push_undo(&mut undo_history, &objects);
                redo_history.clear();
                match workspace_ui.active_tool {
                    Tool::Move => objects[selected_object].translate(transform_axis, direction * step),
                    Tool::Rotate => objects[selected_object].rotate(transform_axis, direction * 0.05),
                    Tool::Scale => objects[selected_object].scale_by(if direction > 0.0 { 1.05 } else { 0.95 }),
                    Tool::Select => {}
                }
            }
            if cfg!(target_os = "android") {
                if workspace_ui.weight_paint_mode && touches().iter().any(|touch| touch.phase == TouchPhase::Ended) {
                    push_undo(&mut undo_history, &objects);
                    redo_history.clear();
                }
                handle_touch_input(&mut camera, &mut input, &mut cube_selected, workspace_ui.edit_mode, workspace_ui.armature_edit_mode, workspace_ui.pose_mode, workspace_ui.weight_paint_mode, &mut objects[selected_object]);
            } else {
                let (mx, my) = mouse_position();
                let mouse = vec2(mx, my);
                if is_mouse_button_pressed(MouseButton::Left) && !workspace_ui.edit_mode && cube_selected {
                    if let Some((axis, screen_axis)) = hit_transform_gizmo(camera, objects[selected_object].location, mouse) {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                        gizmo_drag = Some((axis, mouse, screen_axis));
                    }
                }
                if let Some((axis, previous, screen_axis)) = gizmo_drag {
                    if is_mouse_button_down(MouseButton::Left) {
                        let delta = mouse - previous;
                        let pixels = delta.dot(screen_axis);
                        let amount = pixels / 90.0;
                        match workspace_ui.active_tool {
                            Tool::Move => objects[selected_object].translate(axis, amount),
                            Tool::Rotate => objects[selected_object].rotate(axis, amount * 0.035),
                            Tool::Scale => objects[selected_object].scale_axis(axis, (1.0 + amount * 0.01).clamp(0.5, 1.5)),
                            Tool::Select => {}
                        }
                        gizmo_drag = Some((axis, mouse, screen_axis));
                    }
                    if is_mouse_button_released(MouseButton::Left) {
                        gizmo_drag = None;
                    }
                } else {
                    if workspace_ui.weight_paint_mode && is_mouse_button_pressed(MouseButton::Left) {
                        push_undo(&mut undo_history, &objects);
                        redo_history.clear();
                    }
                    handle_desktop_input(&mut camera, &mut input, &mut cube_selected, workspace_ui.edit_mode, workspace_ui.armature_edit_mode, workspace_ui.pose_mode, workspace_ui.weight_paint_mode, &mut objects[selected_object]);
                }
            }
        }

        set_camera(&camera.frame());
        draw_workspace_grid();

        for (index, object) in objects.iter().enumerate() {
            let evaluated = object.evaluated();
            evaluated.draw((workspace_ui.edit_mode || workspace_ui.armature_edit_mode) && index == selected_object, workspace_ui.shading, workspace_ui.weight_paint_mode && index == selected_object);
        }

        set_default_camera();
        // WorkspaceUi owns all on-screen chrome; avoid drawing the legacy duplicate HUD.
        workspace_ui.draw();
        file_browser.draw();
        if add_menu_open {
            let panel_w = 260.0;
            let panel_h = 182.0;
            let x = 24.0;
            let y = 124.0;
            draw_rectangle(x, y, panel_w, panel_h, Color::from_rgba(25, 29, 36, 245));
            draw_rectangle_lines(x, y, panel_w, panel_h, 1.5, Color::from_rgba(224, 139, 78, 255));
            draw_text(if workspace_ui.edit_mode { "ADD MESH TO EDIT MODE" } else { "ADD OBJECT" }, x + 14.0, y + 24.0, 15.0, WHITE);
            draw_text("1  Cube", x + 16.0, y + 54.0, 14.0, LIGHTGRAY);
            draw_text("2  Plane", x + 16.0, y + 82.0, 14.0, LIGHTGRAY);
            draw_text("3  UV Sphere", x + 16.0, y + 110.0, 14.0, LIGHTGRAY);
            draw_text("4  Humanoid Armature", x + 16.0, y + 138.0, 14.0, LIGHTGRAY);
            draw_text("Esc  Cancel", x + 16.0, y + 166.0, 11.0, GRAY);
        }
        if inset_active {
            let panel_w = 310.0;
            let panel_h = 82.0;
            let x = (screen_width() - panel_w) * 0.5;
            let y = screen_height() - 118.0;
            draw_rectangle(x, y, panel_w, panel_h, Color::from_rgba(25, 29, 36, 245));
            draw_rectangle_lines(x, y, panel_w, panel_h, 1.5, Color::from_rgba(224, 139, 78, 255));
            draw_text("INSET FACES", x + 14.0, y + 22.0, 15.0, WHITE);
            draw_text(&format!("Thickness: {:.3}", inset_amount), x + 14.0, y + 45.0, 14.0, LIGHTGRAY);
            draw_text("Up/Right: increase   Down/Left: decrease   Enter: confirm   Esc: cancel", x + 14.0, y + 67.0, 10.0, GRAY);
        }
        if cube_selected && !workspace_ui.edit_mode && workspace_ui.active_tool != Tool::Select {
            draw_transform_gizmo(camera, objects[selected_object].location);
        }
        draw_text(&project_status, 14.0, screen_height() - 54.0, 13.0, LIGHTGRAY);
        if !numeric_entry.is_empty() {
            draw_numeric_entry(&numeric_entry, transform_axis, workspace_ui.active_tool);
        }
        next_frame().await;
    }
}
