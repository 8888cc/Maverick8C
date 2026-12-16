use macroquad::prelude::*;
use qrcodegen::{QrCode, QrCodeEcc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewportShading { Wireframe, Solid, MaterialPreview, Textured }

impl ViewportShading {
    pub fn next(self) -> Self {
        match self { Self::Wireframe => Self::Solid, Self::Solid => Self::MaterialPreview, Self::MaterialPreview => Self::Textured, Self::Textured => Self::Wireframe }
    }
    pub fn label(self) -> &'static str {
        match self { Self::Wireframe => "Wire", Self::Solid => "Solid", Self::MaterialPreview => "Material", Self::Textured => "Texture" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool { Select, Move, Rotate, Scale }

impl Tool {
    fn label(self) -> &'static str {
        match self { Self::Select => "Select", Self::Move => "Move", Self::Rotate => "Rotate", Self::Scale => "Scale" }
    }
    fn shortcut(self) -> &'static str {
        match self { Self::Select => "Q", Self::Move => "G", Self::Rotate => "R", Self::Scale => "S" }
    }
}

pub struct WorkspaceUi {
    pub active_tool: Tool,
    pub edit_mode: bool,
    pub armature_edit_mode: bool,
    pub pose_mode: bool,
    pub weight_paint_mode: bool,
    pub show_outliner: bool,
    pub show_properties: bool,
    pub show_timeline: bool,
    pub show_display_settings: bool,
    pub ui_scale: f32,
    pub object_count: usize,
    pub selected_object: usize,
    pub shading: ViewportShading,
    pub modifier_summary: Vec<String>,
    pub file_request: Option<u8>,
    pub mcp_panel_open: bool,
    pub mcp_toggle_requested: bool,
    pub mcp_server_enabled: bool,
    pub mcp_allow_edits: bool,
    pub mcp_endpoint: String,
    pub mcp_pairing_token: String,
    pub mcp_status: String,
    pub mcp_copy_requested: Option<u8>,
    pub mcp_qr_visible: bool,
    pub mcp_config_json: String,
    active_workspace: usize,
    selected_property_tab: usize,
}

impl Default for WorkspaceUi {
    fn default() -> Self {
        Self {
            active_tool: Tool::Select,
            edit_mode: false,
            armature_edit_mode: false,
            pose_mode: false,
            weight_paint_mode: false,
            show_outliner: true,
            show_properties: true,
            show_timeline: true,
            show_display_settings: false,
            ui_scale: if screen_width() < 700.0 { 0.78 } else { 1.0 },
            object_count: 1,
            selected_object: 0,
            shading: ViewportShading::Solid,
            modifier_summary: Vec::new(),
            file_request: None,
            mcp_panel_open: false,
            mcp_toggle_requested: false,
            mcp_server_enabled: false,
            mcp_allow_edits: false,
            mcp_endpoint: String::new(),
            mcp_pairing_token: String::new(),
            mcp_status: String::from("Offline"),
            mcp_copy_requested: None,
            mcp_qr_visible: false,
            mcp_config_json: String::new(),
            active_workspace: 0,
            selected_property_tab: 0,
        }
    }
}

impl WorkspaceUi {
    fn s(&self, value: f32) -> f32 { value * self.ui_scale }
    fn hit(&self, p: Vec2, x: f32, y: f32, w: f32, h: f32) -> bool {
        p.x >= self.s(x) && p.x <= self.s(x + w) && p.y >= self.s(y) && p.y <= self.s(y + h)
    }

    // UI clicks are consumed so they never rotate or select the 3D scene underneath.
    pub fn handle_input(&mut self) -> bool {
        // Desktop keyboard shortcuts remain available while the viewport has focus.
        if is_key_pressed(KeyCode::Q) { self.active_tool = Tool::Select; }
        if is_key_pressed(KeyCode::G) { self.active_tool = Tool::Move; }
        if is_key_pressed(KeyCode::R) { self.active_tool = Tool::Rotate; }
        if is_key_pressed(KeyCode::S) { self.active_tool = Tool::Scale; }
        if is_key_pressed(KeyCode::Tab) && !is_key_down(KeyCode::LeftControl) && !is_key_down(KeyCode::RightControl) { self.edit_mode = !self.edit_mode; }
        if is_key_pressed(KeyCode::F5) { self.shading = self.shading.next(); }
        if is_key_pressed(KeyCode::Equal) { self.ui_scale = (self.ui_scale + 0.05).clamp(0.55, 1.6); }
        if is_key_pressed(KeyCode::Minus) { self.ui_scale = (self.ui_scale - 0.05).clamp(0.55, 1.6); }

        let mut press = None;
        if is_mouse_button_pressed(MouseButton::Left) {
            let (x, y) = mouse_position();
            press = Some(Vec2::new(x, y));
        } else {
            for touch in touches() {
                if touch.phase == TouchPhase::Started { press = Some(touch.position); break; }
            }
        }
        let Some(raw) = press else { return false };
        let p = raw / self.ui_scale;
        let w = screen_width() / self.ui_scale;
        let h = screen_height() / self.ui_scale;

        if self.mcp_panel_open {
            let x = (w - 420.0).max(8.0) * 0.5;
            if self.hit(raw, x + 382.0, 84.0, 28.0, 30.0) {
                self.mcp_panel_open = false;
            } else if self.hit(raw, x + 14.0, 230.0, 190.0, 28.0) {
                self.mcp_allow_edits = !self.mcp_allow_edits;
            } else if self.hit(raw, x + 14.0, 334.0, 184.0, 34.0) {
                self.mcp_toggle_requested = true;
            } else if self.hit(raw, x + 210.0, 334.0, 92.0, 34.0) {
                self.mcp_copy_requested = Some(1);
            } else if self.hit(raw, x + 310.0, 334.0, 96.0, 34.0) {
                self.mcp_copy_requested = Some(2);
            } else if self.hit(raw, x + 210.0, 382.0, 196.0, 34.0) {
                self.mcp_copy_requested = Some(3);
            } else if self.hit(raw, x + 14.0, 382.0, 184.0, 34.0) {
                self.mcp_qr_visible = !self.mcp_qr_visible;
            }
            return true;
        }

        if self.show_display_settings {
                if self.hit(raw, w - 350.0, 108.0, 36.0, 32.0) {
                    self.ui_scale = (self.ui_scale - 0.05).clamp(0.55, 1.6);
                } else if self.hit(raw, w - 265.0, 108.0, 36.0, 32.0) {
                    self.ui_scale = (self.ui_scale + 0.05).clamp(0.55, 1.6);
                } else if self.hit(raw, w - 350.0, 150.0, 70.0, 30.0) {
                    self.ui_scale = 0.75;
                } else if self.hit(raw, w - 250.0, 150.0, 70.0, 30.0) {
                    self.ui_scale = 1.0;
                } else if self.hit(raw, w - 150.0, 150.0, 70.0, 30.0) {
                    self.ui_scale = 1.25;
                } else if !cfg!(target_os = "android") && self.hit(raw, w - 350.0, 220.0, 90.0, 30.0) {
                    request_new_screen_size(1280.0, 720.0);
                } else if !cfg!(target_os = "android") && self.hit(raw, w - 250.0, 220.0, 90.0, 30.0) {
                    request_new_screen_size(1600.0, 900.0);
                } else if !cfg!(target_os = "android") && self.hit(raw, w - 150.0, 220.0, 90.0, 30.0) {
                    request_new_screen_size(1920.0, 1080.0);
                } else if self.hit(raw, w - 50.0, 76.0, 36.0, 30.0) {
                    self.show_display_settings = false;
                }
                return true;
        }

        // Main desktop menu and application controls.
        if p.y <= 32.0 {
            if p.x >= w - 46.0 { self.show_display_settings = true; }
            else if p.x >= 150.0 && p.x < 205.0 { self.file_request = Some(1); }
            else if p.x >= 205.0 && p.x < 270.0 { self.file_request = Some(2); }
            else if p.x >= 270.0 && p.x < 320.0 { self.file_request = Some(3); }
            else if p.x >= 320.0 && p.x < 370.0 { self.file_request = Some(4); }
            else if p.x >= 370.0 && p.x < 440.0 { self.mcp_panel_open = true; }
            return true;
        }
        // Workspace tabs.
        if p.y >= 34.0 && p.y <= 66.0 {
            let start = 190.0;
            let tab = ((p.x - start) / 104.0).floor() as isize;
            if (0..5).contains(&tab) { self.active_workspace = tab as usize; }
            return true;
        }
        // Left vertical tool shelf.
        if self.hit(raw, 10.0, 78.0, 48.0, 220.0) {
            let index = ((p.y - 82.0) / 52.0).floor() as usize;
            self.active_tool = match index { 0 => Tool::Select, 1 => Tool::Move, 2 => Tool::Rotate, _ => Tool::Scale };
            return true;
        }
        // Object/Edit mode selector.
        if self.hit(raw, 70.0, 76.0, 145.0, 34.0) {
            self.edit_mode = !self.edit_mode;
            return true;
        }
        // Viewport shading selector: four compact modes beside the viewport header.
        let side_w = if w >= 900.0 { 250.0 } else { 0.0 };
        let shading_x = w - side_w - 270.0;
        if p.y >= 76.0 && p.y <= 110.0 && p.x >= shading_x && p.x <= shading_x + 260.0 {
            let mode = ((p.x - shading_x) / 65.0).floor().clamp(0.0, 3.0) as usize;
            self.shading = [ViewportShading::Wireframe, ViewportShading::Solid, ViewportShading::MaterialPreview, ViewportShading::Textured][mode];
            return true;
        }
        // Compact viewport Add button remains reachable on touch-only devices.
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 68.0 && p.x <= 160.0 {
            self.file_request = Some(5);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 164.0 && p.x <= 300.0 {
            self.file_request = Some(6);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 304.0 && p.x <= 390.0 {
            self.file_request = Some(7);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 394.0 && p.x <= 480.0 {
            self.file_request = Some(8);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 484.0 && p.x <= 590.0 {
            self.file_request = Some(9);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 594.0 && p.x <= 646.0 {
            self.file_request = Some(10);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 650.0 && p.x <= 702.0 {
            self.file_request = Some(11);
            return true;
        }
        if p.y >= 112.0 && p.y <= 144.0 && p.x >= 706.0 && p.x <= 824.0 {
            self.file_request = Some(12);
            return true;
        }
        // Timeline header toggle.
        if p.y >= h - 180.0 && p.y <= h - 140.0 {
            self.show_timeline = !self.show_timeline;
            return true;
        }
        // Right-hand Properties tabs.
        if self.show_properties && w >= 720.0 && p.x >= w - 286.0 && p.x <= w - 244.0 && p.y >= 300.0 {
            self.selected_property_tab = ((p.y - 300.0) / 44.0).floor().clamp(0.0, 5.0) as usize;
            return true;
        }
        // Outliner selection region.
        if self.show_outliner && w >= 720.0 && p.x >= w - 240.0 && p.y >= 132.0 && p.y <= 274.0 {
            let row = ((p.y - 132.0) / 24.0).floor().max(0.0) as usize;
            if row < self.object_count { self.selected_object = row; }
            return true;
        }
        // Footer status strip.
        if p.y >= h - 24.0 { return true; }
        false
    }

    pub fn draw(&self) {
        let w = screen_width() / self.ui_scale;
        let h = screen_height() / self.ui_scale;
        let s = self.ui_scale;
        let header = Color::from_rgba(38, 40, 45, 255);
        let panel = Color::from_rgba(45, 47, 53, 255);
        let panel_dark = Color::from_rgba(34, 36, 41, 255);
        let border = Color::from_rgba(19, 20, 23, 255);
        let fg = Color::from_rgba(218, 220, 224, 255);
        let muted = Color::from_rgba(151, 155, 163, 255);
        let accent = Color::from_rgba(224, 139, 78, 255);
        let side_w = if w >= 900.0 { 250.0 } else { 0.0 };

        // All interface geometry is drawn in logical desktop coordinates then scaled.
        draw_rectangle(0.0, 0.0, w*s, 68.0*s, header);
        draw_rectangle(0.0, 0.0, w*s, 32.0*s, panel_dark);
        draw_text("MAVERICK-8C", 12.0*s, 21.0*s, 16.0*s, fg);
        draw_text("File  Import  Export  Save  Open", 150.0*s, 21.0*s, 11.0*s, muted);
        draw_text("AI MCP", 378.0*s, 21.0*s, 11.0*s, if self.mcp_server_enabled { GREEN } else { accent });
        draw_text("⚙", (w - 35.0)*s, 22.0*s, 18.0*s, fg);
        draw_line(0.0, 32.0*s, w*s, 32.0*s, 1.0*s, border);

        let tabs = ["Layout", "Modeling", "Sculpting", "UV Editing", "Shading"];
        for (i, tab) in tabs.iter().enumerate() {
            let x = 190.0 + i as f32 * 104.0;
            if self.active_workspace == i { draw_rectangle(x*s, 36.0*s, 96.0*s, 28.0*s, panel); }
            draw_text(tab, (x + 10.0)*s, 55.0*s, 12.0*s, if self.active_workspace == i { fg } else { muted });
        }
        draw_line(0.0, 68.0*s, w*s, 68.0*s, 1.0*s, border);

        // Left toolbar, using familiar Blender-style icon slots and labels.
        draw_rectangle(8.0*s, 78.0*s, 52.0*s, 224.0*s, panel_dark);
        let tools = [("↖", "Select"), ("✥", "Move"), ("⟳", "Rotate"), ("□", "Scale")];
        for (i, (glyph, _)) in tools.iter().enumerate() {
            let y = 82.0 + i as f32 * 54.0;
            let active = self.active_tool as usize == i;
            if active { draw_rectangle(12.0*s, y*s, 44.0*s, 48.0*s, Color::from_rgba(75, 61, 48, 255)); }
            draw_text(glyph, 24.0*s, (y + 31.0)*s, 22.0*s, if active { accent } else { fg });
        }

        // Viewport header and mode selector.
        draw_rectangle(68.0*s, 76.0*s, 148.0*s, 34.0*s, panel_dark);
        draw_text(if self.edit_mode { "Edit Mode  ▾" } else { "Object Mode  ▾" }, 78.0*s, 98.0*s, 13.0*s, fg);
        draw_text("View   Select   Add   Object", 228.0*s, 98.0*s, 12.0*s, muted);
        let shading_x = w - side_w - 270.0;
        let shading_modes = [ViewportShading::Wireframe, ViewportShading::Solid, ViewportShading::MaterialPreview, ViewportShading::Textured];
        for (index, mode) in shading_modes.iter().enumerate() {
            let bx = shading_x + index as f32 * 65.0;
            let active = self.shading == *mode;
            draw_rectangle(bx*s, 79.0*s, 61.0*s, 27.0*s, if active { Color::from_rgba(75, 61, 48, 255) } else { panel_dark });
            draw_text(mode.label(), (bx + 5.0)*s, 97.0*s, 9.5*s, if active { accent } else { muted });
        }
        draw_text("Add  +", 76.0*s, 128.0*s, 11.0*s, accent);
        draw_text(if self.armature_edit_mode { "Armature Edit  [ON]" } else { "Armature Edit" }, 168.0*s, 128.0*s, 10.0*s, if self.armature_edit_mode { YELLOW } else { muted });
        draw_text("Extrude", 306.0*s, 128.0*s, 10.0*s, muted);
        draw_text("Delete Bone", 396.0*s, 128.0*s, 10.0*s, muted);
        draw_text(if self.pose_mode { "Pose Mode [ON]" } else { "Pose Mode" }, 486.0*s, 128.0*s, 10.0*s, if self.pose_mode { YELLOW } else { muted });
        draw_text("−", 610.0*s, 128.0*s, 14.0*s, muted);
        draw_text("+", 666.0*s, 128.0*s, 14.0*s, muted);
        draw_text(if self.weight_paint_mode { "Weight Paint [ON]" } else { "Weight Paint" }, 712.0*s, 128.0*s, 10.0*s, if self.weight_paint_mode { YELLOW } else { muted });

        // Outliner and Properties occupy a docked right column on desktop widths.
        if self.show_outliner && side_w > 0.0 {
            let x = w - side_w;
            draw_rectangle(x*s, 76.0*s, side_w*s, 206.0*s, panel_dark);
            draw_text("OUTLINER", (x + 12.0)*s, 98.0*s, 12.0*s, muted);
            draw_line(x*s, 108.0*s, w*s, 108.0*s, 1.0*s, border);
            draw_text("▾  Scene Collection", (x + 12.0)*s, 132.0*s, 13.0*s, fg);
            for index in 0..self.object_count.min(6) {
                let row_y = 148.0 + index as f32 * 24.0;
                if self.selected_object == index {
                    draw_rectangle((x + 8.0)*s, (row_y - 16.0)*s, 234.0*s, 22.0*s, panel);
                }
                let label = if index == 0 { "Cube".to_string() } else { format!("Cube.{:03}", index) };
                draw_text(&format!("   ◈  {}", label), (x + 24.0)*s, row_y*s, 12.0*s, if self.selected_object == index { accent } else { muted });
            }
            if self.object_count > 6 {
                draw_text(&format!("   + {} more", self.object_count - 6), (x + 24.0)*s, 298.0*s, 11.0*s, muted);
            }
        }
        if self.show_properties && side_w > 0.0 {
            let x = w - side_w;
            let y = 290.0;
            draw_rectangle(x*s, y*s, side_w*s, (h - y - 30.0).max(100.0)*s, panel_dark);
            draw_text("PROPERTIES", (x + 12.0)*s, (y + 22.0)*s, 12.0*s, muted);
            let labels = ["Tool", "Render", "Output", "Object", "Modifier", "Material"];
            for (i, label) in labels.iter().enumerate() {
                let ty = y + 38.0 + i as f32 * 44.0;
                if self.selected_property_tab == i { draw_rectangle((x + 8.0)*s, ty*s, 234.0*s, 36.0*s, panel); }
                draw_text(label, (x + 20.0)*s, (ty + 23.0)*s, 12.0*s, if self.selected_property_tab == i { fg } else { muted });
            }
            if self.selected_property_tab == 4 {
                draw_text("MODIFIER STACK", (x + 12.0)*s, (y + 324.0)*s, 12.0*s, fg);
                if self.modifier_summary.is_empty() {
                    draw_text("No modifiers", (x + 12.0)*s, (y + 350.0)*s, 11.0*s, muted);
                } else {
                    for (index, modifier) in self.modifier_summary.iter().enumerate() {
                        draw_text(&format!("{}  {}", index + 1, modifier), (x + 12.0)*s, (y + 350.0 + index as f32 * 24.0)*s, 10.0*s, fg);
                    }
                }
                draw_text("Shift+M Mirror  |  Ctrl+1/2 Subdivide", (x + 12.0)*s, (h - 104.0)*s, 8.5*s, muted);
                draw_text("Ctrl+B Union  |  Ctrl+Shift+B Difference", (x + 12.0)*s, (h - 84.0)*s, 8.0*s, muted);
                draw_text("Ctrl+Alt+B Intersect  |  Ctrl+Shift+V Bevel", (x + 12.0)*s, (h - 64.0)*s, 7.5*s, muted);
                draw_text("Ctrl+Alt+V Segments  |  Ctrl+Shift+↑/↓ Width", (x + 12.0)*s, (h - 44.0)*s, 7.5*s, muted);
            }
            draw_text("Transform", (x + 12.0)*s, (y + 324.0)*s, 13.0*s, fg);
            draw_text("Location     X  0.000", (x + 12.0)*s, (y + 352.0)*s, 11.0*s, muted);
            draw_text("             Y  0.000", (x + 12.0)*s, (y + 374.0)*s, 11.0*s, muted);
            draw_text("             Z  0.000", (x + 12.0)*s, (y + 396.0)*s, 11.0*s, muted);
        }

        // Timeline dock.
        if self.show_timeline {
            let timeline_h = 142.0;
            let y = h - timeline_h - 26.0;
            draw_rectangle(68.0*s, y*s, (w - 68.0 - side_w)*s, timeline_h*s, panel_dark);
            draw_rectangle(68.0*s, y*s, (w - 68.0 - side_w)*s, 28.0*s, panel);
            draw_text("TIMELINE", 80.0*s, (y + 19.0)*s, 11.0*s, muted);
            draw_text("‹   ▶   ›", 176.0*s, (y + 19.0)*s, 13.0*s, fg);
            for i in 0..=10 {
                let x = 88.0 + i as f32 * ((w - 110.0 - side_w).max(100.0) / 10.0);
                draw_line(x*s, (y + 42.0)*s, x*s, (y + 126.0)*s, 1.0*s, Color::from_rgba(67, 70, 77, 255));
                draw_text(&(i * 10).to_string(), (x + 3.0)*s, (y + 40.0)*s, 9.0*s, muted);
            }
        }

        // Status bar.
        draw_rectangle(0.0, (h - 24.0)*s, w*s, 24.0*s, panel_dark);
        draw_text(if self.weight_paint_mode { "WEIGHT PAINT" } else if self.pose_mode { "POSE MODE" } else if self.armature_edit_mode { "ARMATURE EDIT" } else if self.edit_mode { "EDIT MODE" } else { "OBJECT MODE" }, 10.0*s, (h - 8.0)*s, 10.0*s, accent);
        draw_text(self.active_tool.label(), 112.0*s, (h - 8.0)*s, 10.0*s, fg);
        draw_text("Maverick-8C  |  Blender-style workspace", 220.0*s, (h - 8.0)*s, 10.0*s, muted);

        if self.mcp_panel_open {
            draw_rectangle(0.0, 0.0, w*s, h*s, Color::from_rgba(0, 0, 0, 185));
            let x = (w - 420.0).max(8.0) * 0.5;
            let y = 68.0;
            draw_rectangle(x*s, y*s, 420.0*s, 366.0*s, panel);
            draw_rectangle_lines(x*s, y*s, 420.0*s, 366.0*s, 1.5*s, accent);
            draw_text("LOCAL AI / MCP PAIRING", (x + 14.0)*s, (y + 25.0)*s, 14.0*s, fg);
            draw_text(&format!("Status: {}", self.mcp_status), (x + 14.0)*s, (y + 52.0)*s, 10.5*s, if self.mcp_server_enabled { GREEN } else { muted });
            draw_text("MCP endpoint", (x + 14.0)*s, (y + 80.0)*s, 10.0*s, muted);
            draw_text(if self.mcp_endpoint.is_empty() { "Start server to generate address" } else { &self.mcp_endpoint }, (x + 14.0)*s, (y + 98.0)*s, 9.5*s, fg);
            draw_text("Bearer token — treat this like a password", (x + 14.0)*s, (y + 125.0)*s, 10.0*s, muted);
            let token_display = if self.mcp_pairing_token.is_empty() { "Generated on start" } else { &self.mcp_pairing_token };
            draw_text(token_display, (x + 14.0)*s, (y + 143.0)*s, 8.5*s, fg);
            draw_text("Client profile: Generic Streamable HTTP", (x + 14.0)*s, (y + 170.0)*s, 9.5*s, accent);
            draw_text("Use the endpoint as URL and add Authorization: Bearer <token>.", (x + 14.0)*s, (y + 190.0)*s, 8.5*s, muted);
            if self.mcp_qr_visible && self.mcp_server_enabled {
                draw_mcp_qr(&self.mcp_config_json, (x + 278.0)*s, (y + 48.0)*s, 126.0*s);
                draw_text("Scan config", (x + 305.0)*s, (y + 188.0)*s, 8.0*s, muted);
            } else {
                draw_text("QR contains endpoint + bearer token.", (x + 14.0)*s, (y + 215.0)*s, 8.5*s, muted);
            }
            draw_text(if self.mcp_allow_edits { "Private Wi-Fi only. Paired clients can edit this scene." } else { "Private Wi-Fi only. Paired clients are read-only." }, (x + 14.0)*s, (y + 222.0)*s, 8.0*s, Color::from_rgba(235, 170, 100, 255));
            draw_text("AI scene access", (x + 14.0)*s, (y + 235.0)*s, 9.5*s, muted);
            draw_rectangle((x + 14.0)*s, (y + 240.0)*s, 190.0*s, 22.0*s, panel_dark);
            draw_rectangle_lines((x + 14.0)*s, (y + 240.0)*s, 190.0*s, 22.0*s, 1.0*s, if self.mcp_allow_edits { GREEN } else { accent });
            draw_text(if self.mcp_allow_edits { "ALLOW AI EDITS: ON" } else { "READ-ONLY: ON" }, (x + 24.0)*s, (y + 255.0)*s, 9.0*s, if self.mcp_allow_edits { GREEN } else { accent });
            draw_rectangle((x + 14.0)*s, (y + 266.0)*s, 184.0*s, 34.0*s, panel_dark);
            draw_rectangle_lines((x + 14.0)*s, (y + 266.0)*s, 184.0*s, 34.0*s, 1.0*s, accent);
            draw_text(if self.mcp_server_enabled { "STOP SERVER" } else { "START SERVER" }, (x + 30.0)*s, (y + 288.0)*s, 10.0*s, accent);
            draw_rectangle((x + 210.0)*s, (y + 266.0)*s, 92.0*s, 34.0*s, panel_dark);
            draw_text("COPY URL", (x + 222.0)*s, (y + 288.0)*s, 9.0*s, fg);
            draw_rectangle((x + 310.0)*s, (y + 266.0)*s, 96.0*s, 34.0*s, panel_dark);
            draw_text("COPY TOKEN", (x + 317.0)*s, (y + 288.0)*s, 8.5*s, fg);
            draw_rectangle((x + 14.0)*s, (y + 314.0)*s, 184.0*s, 34.0*s, panel_dark);
            draw_text(if self.mcp_qr_visible { "HIDE QR" } else { "SHOW QR" }, (x + 54.0)*s, (y + 336.0)*s, 9.0*s, fg);
            draw_rectangle((x + 210.0)*s, (y + 314.0)*s, 196.0*s, 34.0*s, panel_dark);
            draw_text("COPY CLIENT CONFIG", (x + 224.0)*s, (y + 336.0)*s, 9.0*s, fg);
            draw_text("×", (x + 390.0)*s, (y + 23.0)*s, 17.0*s, fg);
        }

        if self.show_display_settings {
            draw_rectangle(0.0, 0.0, w*s, h*s, Color::from_rgba(0, 0, 0, 145));
            let x = w - 370.0;
            let y = 70.0;
            draw_rectangle(x*s, y*s, 350.0*s, 205.0*s, panel);
            draw_rectangle_lines(x*s, y*s, 350.0*s, 205.0*s, 1.0*s, border);
            draw_text("DISPLAY SETTINGS", (x + 14.0)*s, (y + 24.0)*s, 14.0*s, fg);
            draw_text("UI Scale", (x + 14.0)*s, (y + 58.0)*s, 12.0*s, muted);
            draw_text("−", (w - 330.0)*s, (y + 57.0)*s, 20.0*s, fg);
            draw_text(&format!("{:.0}%", self.ui_scale * 100.0), (w - 285.0)*s, (y + 57.0)*s, 13.0*s, fg);
            draw_text("+", (w - 255.0)*s, (y + 57.0)*s, 20.0*s, fg);
            draw_text("75%", (w - 330.0)*s, (y + 100.0)*s, 11.0*s, muted);
            draw_text("100%", (w - 230.0)*s, (y + 100.0)*s, 11.0*s, muted);
            draw_text("125%", (w - 130.0)*s, (y + 100.0)*s, 11.0*s, muted);
            draw_text("Window size", (x + 14.0)*s, (y + 145.0)*s, 12.0*s, muted);
            if cfg!(target_os = "android") {
                draw_text("Controlled by device display settings", (x + 14.0)*s, (y + 178.0)*s, 10.0*s, muted);
            } else {
                for (bx, label) in [(w - 350.0, "1280×720"), (w - 250.0, "1600×900"), (w - 150.0, "1920×1080")] {
                    draw_rectangle(bx*s, (y + 158.0)*s, 88.0*s, 30.0*s, panel_dark);
                    draw_text(label, (bx + 7.0)*s, (y + 178.0)*s, 10.0*s, fg);
                }
            }
            draw_text("×", (w - 42.0)*s, (y + 22.0)*s, 18.0*s, fg);
        }
    }
}

fn draw_mcp_qr(payload: &str, x: f32, y: f32, size: f32) {
    if payload.is_empty() { return; }
    let Ok(qr) = QrCode::encode_text(payload, QrCodeEcc::Medium) else { return; };
    let modules = qr.size();
    let quiet = 4.0_f32;
    let cell = size / (modules as f32 + quiet * 2.0);
    draw_rectangle(x, y, size, size, WHITE);
    for row in 0..modules {
        for column in 0..modules {
            if qr.get_module(column, row) {
                draw_rectangle(
                    x + (column as f32 + quiet) * cell,
                    y + (row as f32 + quiet) * cell,
                    cell + 0.15,
                    cell + 0.15,
                    BLACK,
                );
            }
        }
    }
}
