use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Move,
    Rotate,
    Scale,
}

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Move => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Select => "Q",
            Self::Move => "G",
            Self::Rotate => "R",
            Self::Scale => "S",
        }
    }
}

pub struct WorkspaceUi {
    pub active_tool: Tool,
    pub edit_mode: bool,
    pub show_scene_panel: bool,
}

impl Default for WorkspaceUi {
    fn default() -> Self {
        Self {
            active_tool: Tool::Select,
            edit_mode: false,
            show_scene_panel: true,
        }
    }
}

impl WorkspaceUi {
    // Returns true when a pointer press is consumed by the interface.
    pub fn handle_input(&mut self) -> bool {
        let mut press = None;
        if is_mouse_button_pressed(MouseButton::Left) {
            let (x, y) = mouse_position();
            press = Some(Vec2::new(x, y));
        } else {
            for touch in get_touches() {
                if touch.phase == TouchPhase::Started {
                    press = Some(touch.position);
                    break;
                }
            }
        }

        let Some(point) = press else { return false };
        let width = screen_width();
        let height = screen_height();

        // Header controls: mode switch and scene-panel visibility.
        if point.y <= 58.0 {
            if point.x >= 132.0 && point.x <= 245.0 {
                self.edit_mode = !self.edit_mode;
            } else if point.x >= width - 62.0 {
                self.show_scene_panel = !self.show_scene_panel;
            }
            return true;
        }

        // Tool rail.
        let rail_x = 12.0;
        let rail_y = 72.0;
        if point.x >= rail_x && point.x <= rail_x + 52.0
            && point.y >= rail_y && point.y <= rail_y + 4.0 * 54.0
        {
            let index = ((point.y - rail_y) / 54.0) as usize;
            self.active_tool = match index {
                0 => Tool::Select,
                1 => Tool::Move,
                2 => Tool::Rotate,
                _ => Tool::Scale,
            };
            return true;
        }

        // Footer is reserved for status and tool hints.
        if point.y >= height - 36.0 {
            return true;
        }

        // Optional scene panel on wide layouts.
        if width >= 760.0 && self.show_scene_panel
            && point.x >= width - 196.0 && point.y >= 64.0 && point.y < 250.0
        {
            return true;
        }

        false
    }

    pub fn draw(&self) {
        let width = screen_width();
        let height = screen_height();
        let panel = Color::from_rgba(24, 27, 33, 245);
        let panel_alt = Color::from_rgba(32, 36, 43, 250);
        let border = Color::from_rgba(61, 68, 79, 255);
        let text = Color::from_rgba(226, 231, 238, 255);
        let muted = Color::from_rgba(143, 152, 165, 255);
        let accent = Color::from_rgba(218, 132, 75, 255);

        // Top application bar.
        draw_rectangle(0.0, 0.0, width, 58.0, panel);
        draw_line(0.0, 58.0, width, 58.0, border);
        draw_text("MAVERICK", 16.0, 25.0, 18.0, text);
        draw_text("8C", 100.0, 25.0, 18.0, accent);
        draw_text("SCENE", 16.0, 43.0, 9.0, muted);

        let mode_x = 136.0;
        draw_rectangle(mode_x, 10.0, 108.0, 36.0, panel_alt);
        draw_rectangle(
            mode_x + if self.edit_mode { 54.0 } else { 2.0 },
            12.0,
            52.0,
            32.0,
            Color::from_rgba(74, 80, 91, 255),
        );
        draw_text("OBJECT", mode_x + 7.0, 32.0, 10.0, if !self.edit_mode { text } else { muted });
        draw_text("EDIT", mode_x + 68.0, 32.0, 10.0, if self.edit_mode { text } else { muted });

        let panel_button_x = width - 48.0;
        draw_rectangle(panel_button_x, 10.0, 36.0, 36.0, panel_alt);
        draw_rectangle_lines(panel_button_x, 10.0, 36.0, 36.0, 1.0, border);
        draw_text("≡", panel_button_x + 11.0, 35.0, 21.0, text);

        // Left tool rail.
        draw_rectangle(12.0, 72.0, 52.0, 216.0, panel);
        draw_rectangle_lines(12.0, 72.0, 52.0, 216.0, 1.0, border);
        let tools = [Tool::Select, Tool::Move, Tool::Rotate, Tool::Scale];
        let glyphs = ["↖", "✥", "⟳", "□"];
        for (index, tool) in tools.iter().enumerate() {
            let y = 76.0 + index as f32 * 53.0;
            let active = self.active_tool == *tool;
            if active {
                draw_rectangle(16.0, y, 44.0, 46.0, Color::from_rgba(76, 54, 43, 255));
                draw_rectangle(16.0, y, 3.0, 46.0, accent);
            }
            draw_text(glyphs[index], 29.0, y + 25.0, 21.0, if active { accent } else { text });
            draw_text(tool.shortcut(), 48.0, y + 39.0, 8.0, muted);
        }

        // Scene panel appears only when there is room.
        if width >= 760.0 && self.show_scene_panel {
            let x = width - 190.0;
            draw_rectangle(x, 72.0, 178.0, 172.0, panel);
            draw_rectangle_lines(x, 72.0, 178.0, 172.0, 1.0, border);
            draw_text("OUTLINER", x + 12.0, 94.0, 12.0, muted);
            draw_line(x + 10.0, 104.0, x + 168.0, 104.0, border);
            draw_text("▾  Collection", x + 12.0, 128.0, 13.0, text);
            draw_text("   ◇  Camera", x + 20.0, 154.0, 12.0, muted);
            draw_text("   ◈  Cube", x + 20.0, 180.0, 12.0, accent);
            draw_text("   ◇  Light", x + 20.0, 206.0, 12.0, muted);
        }

        // Footer/status bar.
        draw_rectangle(0.0, height - 34.0, width, 34.0, panel);
        draw_line(0.0, height - 34.0, width, height - 34.0, border);
        let mode = if self.edit_mode { "EDIT MODE" } else { "OBJECT MODE" };
        draw_text(mode, 14.0, height - 13.0, 10.0, accent);
        draw_text(self.active_tool.label(), 112.0, height - 13.0, 10.0, text);
        let hint = format!("{}  /  {}", self.active_tool.shortcut(), self.active_tool.label());
        let hint_width = measure_text(&hint, None, 10, 1.0).width;
        draw_text(&hint, width - hint_width - 14.0, height - 13.0, 10.0, muted);
    }
}
