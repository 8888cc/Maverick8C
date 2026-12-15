use macroquad::prelude::*;
use std::collections::HashMap;
mod ui;
mod modeling;
use ui::{WorkspaceUi, Tool};
use modeling::{ModelingMesh, ComponentMode};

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

fn handle_desktop_input(camera: &mut OrbitCamera, state: &mut InputState, selected: &mut bool, edit_mode: bool, model: &mut ModelingMesh) {
    let (mouse_x, mouse_y) = mouse_position();
    let mouse = Vec2::new(mouse_x, mouse_y);
    if is_mouse_button_pressed(MouseButton::Left) {
        state.mouse_dragging = true;
        state.previous_mouse = mouse;
        if edit_mode { let (origin, direction) = screen_ray(*camera, mouse); model.pick_component(origin, direction); }
        if ray_hits_default_cube(*camera, mouse) {
            *selected = true;
        } else {
            *selected = false;
        }
    }
    if is_mouse_button_down(MouseButton::Left) && state.mouse_dragging {
        let delta = mouse - state.previous_mouse;
        if delta.length_squared() > 0.0 {
            camera.orbit(delta);
        }
        state.previous_mouse = mouse;
    }
    if is_mouse_button_released(MouseButton::Left) {
        state.mouse_dragging = false;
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

fn handle_touch_input(camera: &mut OrbitCamera, state: &mut InputState, selected: &mut bool, edit_mode: bool, model: &mut ModelingMesh) {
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
                if edit_mode {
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
    let mut cube_selected = false;
    let mut workspace_ui = WorkspaceUi::default();
    let mut model = ModelingMesh::default();
    let mut transform_axis = 0usize;

    loop {
        clear_background(Color::from_rgba(29, 33, 39, 255));

        let ui_consumed_input = workspace_ui.handle_input();
        if !ui_consumed_input {
            if is_key_pressed(KeyCode::Key1) { model.component_mode = ComponentMode::Vertex; }
            if is_key_pressed(KeyCode::Key2) { model.component_mode = ComponentMode::Edge; }
            if is_key_pressed(KeyCode::Key3) { model.component_mode = ComponentMode::Face; }
            if is_key_pressed(KeyCode::X) { transform_axis = 0; }
            if is_key_pressed(KeyCode::Y) { transform_axis = 1; }
            if is_key_pressed(KeyCode::Z) { transform_axis = 2; }
            if workspace_ui.edit_mode && is_key_pressed(KeyCode::E) {
                model.extrude_selected_face(1.0);
            }
            let step = if is_key_down(KeyCode::LeftShift) { 0.1 } else { 0.02 };
            let positive = is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::Up);
            let negative = is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Down);
            let direction = (if positive { 1.0 } else { 0.0 }) - (if negative { 1.0 } else { 0.0 });
            if direction != 0.0 {
                match workspace_ui.active_tool {
                    Tool::Move => model.translate(transform_axis, direction * step),
                    Tool::Rotate => model.rotate(transform_axis, direction * 0.05),
                    Tool::Scale => model.scale_by(if direction > 0.0 { 1.05 } else { 0.95 }),
                    Tool::Select => {}
                }
            }
            if cfg!(target_os = "android") {
                handle_touch_input(&mut camera, &mut input, &mut cube_selected, workspace_ui.edit_mode, &mut model);
            } else {
                handle_desktop_input(&mut camera, &mut input, &mut cube_selected, workspace_ui.edit_mode, &mut model);
            }
        }

        set_camera(&camera.frame());
        draw_workspace_grid();

        model.draw(workspace_ui.edit_mode);

        set_default_camera();
        // WorkspaceUi owns all on-screen chrome; avoid drawing the legacy duplicate HUD.
        workspace_ui.draw();
        next_frame().await;
    }
}
