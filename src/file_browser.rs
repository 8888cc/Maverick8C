use crate::modeling::ModelingMesh;
use macroquad::prelude::{draw_rectangle, draw_rectangle_lines, draw_text, is_key_pressed, is_mouse_button_pressed, mouse_position, touches, vec3, Color, KeyCode, TouchPhase, WHITE, LIGHTGRAY, GRAY, YELLOW};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrowserMode { Import, Export }

pub struct FileBrowser {
    pub active: bool,
    mode: BrowserMode,
    directory: PathBuf,
    entries: Vec<PathBuf>,
    selected: Option<usize>,
    filename: String,
    status: String,
    scroll: usize,
}

impl Default for FileBrowser {
    fn default() -> Self {
        Self { active: false, mode: BrowserMode::Import, directory: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")), entries: Vec::new(), selected: None, filename: String::from("model.obj"), status: String::new(), scroll: 0 }
    }
}

impl FileBrowser {
    pub fn open(&mut self, mode: BrowserMode) {
        self.mode = mode;
        self.active = true;
        self.selected = None;
        self.scroll = 0;
        self.status = String::new();
        if mode == BrowserMode::Export { self.filename = String::from("model.obj"); }
        self.refresh();
    }

    fn refresh(&mut self) {
        self.entries.clear();
        if let Ok(read) = fs::read_dir(&self.directory) {
            for entry in read.flatten() {
                let path = entry.path();
                if path.is_dir() || path.extension().and_then(|s| s.to_str()).is_some_and(|s| (s.eq_ignore_ascii_case("obj") || s.eq_ignore_ascii_case("stl") || s.eq_ignore_ascii_case("ply"))) {
                    self.entries.push(path);
                }
            }
        }
        self.entries.sort_by_key(|p| (!p.is_dir(), p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()));
        self.selected = None;
    }

    fn selected_path(&self) -> Option<PathBuf> { self.selected.and_then(|i| self.entries.get(i).cloned()) }

    pub fn handle_input(&mut self, objects: &mut Vec<ModelingMesh>, selected_object: &mut usize) -> bool {
        if !self.active { return false; }
        if is_key_pressed(KeyCode::Escape) { self.active = false; return true; }
        if is_key_pressed(KeyCode::Backspace) && self.mode == BrowserMode::Export { self.filename.pop(); }
        if is_key_pressed(KeyCode::Enter) {
            if let Some(path) = self.selected_path() {
                if path.is_dir() { self.directory = path; self.scroll = 0; self.refresh(); }
                else if self.mode == BrowserMode::Import {
                    match import_mesh(&path) {
                        Ok(mut imported) => {
                            if imported.is_empty() { self.status = String::from("No mesh objects found."); }
                            else {
                                let count = imported.len();
                                objects.append(&mut imported);
                                *selected_object = objects.len().saturating_sub(count);
                                self.status = format!("Imported {} mesh object(s).", count);
                                self.active = false;
                            }
                        }
                        Err(error) => self.status = error,
                    }
                } else {
                    self.filename = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                }
            } else if self.mode == BrowserMode::Export {
                match export_mesh(objects, &self.directory.join(&self.filename)) {
                    Ok(()) => { self.status = format!("Exported {}", self.filename); self.active = false; }
                    Err(error) => self.status = error,
                }
            }
        }
        if is_key_pressed(KeyCode::Up) { self.selected = Some(self.selected.unwrap_or(0).saturating_sub(1)); }
        if is_key_pressed(KeyCode::Down) { self.selected = Some((self.selected.unwrap_or(0) + 1).min(self.entries.len().saturating_sub(1))); }
        if let Some(ch) = macroquad::input::get_char_pressed() {
            if self.mode == BrowserMode::Export && (ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ' ')) && self.filename.len() < 96 { self.filename.push(ch); }
        }

        let mut click = None;
        if is_mouse_button_pressed(macroquad::prelude::MouseButton::Left) {
            let (x, y) = mouse_position(); click = Some((x, y));
        } else {
            for touch in touches() { if touch.phase == TouchPhase::Started { click = Some((touch.position.x, touch.position.y)); break; } }
        }
        if let Some((x, y)) = click {
            let w = macroquad::prelude::screen_width();
            let h = macroquad::prelude::screen_height();
            let panel_x = 16.0; let panel_y = 16.0; let panel_w = w - 32.0; let panel_h = h - 32.0;
            if x < panel_x + 70.0 && y < panel_y + 58.0 {
                self.directory.pop();
                self.refresh();
            } else if x >= panel_x + 12.0 && x <= panel_x + panel_w - 12.0 && y >= panel_y + 92.0 && y < panel_y + panel_h - 90.0 {
                let row = ((y - (panel_y + 92.0)) / 30.0) as usize + self.scroll;
                if row < self.entries.len() {
                    if self.selected == Some(row) {
                        let path = self.entries[row].clone();
                        if path.is_dir() { self.directory = path; self.scroll = 0; self.refresh(); }
                        else if self.mode == BrowserMode::Import {
                            match import_obj(&path) {
                                Ok(mut imported) if !imported.is_empty() => {
                                    let count = imported.len(); objects.append(&mut imported);
                                    *selected_object = objects.len().saturating_sub(count);
                                    self.status = format!("Imported {} mesh object(s).", count); self.active = false;
                                }
                                Ok(_) => self.status = String::from("No mesh objects found."),
                                Err(error) => self.status = error,
                            }
                        } else { self.filename = path.file_name().unwrap_or_default().to_string_lossy().into_owned(); }
                    } else { self.selected = Some(row); }
                }
            } else if self.mode == BrowserMode::Export && y >= panel_y + panel_h - 72.0 && x >= panel_x + panel_w - 150.0 {
                match export_mesh(objects, &self.directory.join(&self.filename)) {
                    Ok(()) => { self.status = format!("Exported {}", self.filename); self.active = false; }
                    Err(error) => self.status = error,
                }
            } else if x >= panel_x + panel_w - 48.0 && y < panel_y + 48.0 { self.active = false; }
        }
        true
    }

    pub fn draw(&self) {
        if !self.active { return; }
        let w = macroquad::prelude::screen_width(); let h = macroquad::prelude::screen_height();
        let x = 16.0; let y = 16.0; let pw = w - 32.0; let ph = h - 32.0;
        let bg = Color::from_rgba(25, 28, 34, 250);
        let panel = Color::from_rgba(39, 43, 51, 255);
        let accent = Color::from_rgba(224, 139, 78, 255);
        draw_rectangle(0.0, 0.0, w, h, Color::from_rgba(0, 0, 0, 190));
        draw_rectangle(x, y, pw, ph, bg);
        draw_rectangle_lines(x, y, pw, ph, 2.0, accent);
        draw_text(if self.mode == BrowserMode::Import { "IMPORT MODEL" } else { "EXPORT MODEL" }, x + 18.0, y + 28.0, 20.0, WHITE);
        draw_text("OBJ, STL and ASCII PLY mesh files  |  Directories", x + 18.0, y + 52.0, 12.0, GRAY);
        draw_text("↑ Parent", x + 18.0, y + 78.0, 13.0, accent);
        let path = self.directory.to_string_lossy();
        let shown_path = if path.chars().count() > 70 { format!("…{}", path.chars().rev().take(67).collect::<String>().chars().rev().collect::<String>()) } else { path.to_string() };
        draw_text(&shown_path, x + 105.0, y + 78.0, 12.0, LIGHTGRAY);
        let visible = ((ph - 190.0) / 30.0).max(1.0) as usize;
        for (visible_index, entry) in self.entries.iter().skip(self.scroll).take(visible).enumerate() {
            let index = self.scroll + visible_index;
            let row_y = y + 92.0 + visible_index as f32 * 30.0;
            if self.selected == Some(index) { draw_rectangle(x + 12.0, row_y, pw - 24.0, 27.0, panel); }
            let name = entry.file_name().unwrap_or_default().to_string_lossy();
            let label = if entry.is_dir() { format!("▸  {}/", name) } else { format!("◇  {}", name) };
            draw_text(&label, x + 24.0, row_y + 19.0, 14.0, if self.selected == Some(index) { accent } else { LIGHTGRAY });
        }
        if self.mode == BrowserMode::Export {
            draw_rectangle(x + 12.0, y + ph - 72.0, pw - 174.0, 42.0, panel);
            draw_text(&self.filename, x + 22.0, y + ph - 45.0, 13.0, WHITE);
            draw_rectangle(x + pw - 150.0, y + ph - 72.0, 138.0, 42.0, accent);
            draw_text("EXPORT MESH", x + pw - 132.0, y + ph - 45.0, 14.0, WHITE);
        }
        draw_text("Tap a folder to open • Tap a file twice to select/import • Enter confirms • Esc closes", x + 18.0, y + ph - 16.0, 10.0, GRAY);
        if !self.status.is_empty() { draw_text(&self.status, x + 18.0, y + ph - 88.0, 11.0, YELLOW); }
    }
}

fn export_obj(objects: &[ModelingMesh], path: &Path) -> Result<(), String> {
    let mut output = String::from("# Maverick-8C OBJ export\n");
    let mut offset = 1usize;
    for (object_index, object) in objects.iter().enumerate() {
        let mesh = object.evaluated();
        if mesh.vertices.is_empty() || mesh.faces.is_empty() { continue; }
        output.push_str(&format!("o Object_{}\n", object_index + 1));
        for vertex in &mesh.vertices {
            let p = vec3(vertex.x * object.scale.x, vertex.y * object.scale.y, vertex.z * object.scale.z);
            let (sx,cx)=object.rotation.x.sin_cos(); let (sy,cy)=object.rotation.y.sin_cos(); let (sz,cz)=object.rotation.z.sin_cos();
            let p=vec3(p.x,p.y*cx-p.z*sx,p.y*sx+p.z*cx);
            let p=vec3(p.x*cy+p.z*sy,p.y,-p.x*sy+p.z*cy);
            let p=vec3(p.x*cz-p.y*sz,p.x*sz+p.y*cz,p.z)+object.location;
            output.push_str(&format!("v {:.7} {:.7} {:.7}\n",p.x,p.y,p.z));
        }
        for face in &mesh.faces {
            if face.len()<3 || face.iter().any(|i| *i>=mesh.vertices.len()) { continue; }
            output.push('f');
            for index in face { output.push_str(&format!(" {}", offset + index)); }
            output.push('\n');
        }
        offset += mesh.vertices.len();
    }
    let destination = if path.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("obj")) { path.to_path_buf() } else { path.with_extension("obj") };
    fs::write(destination, output).map_err(|e| format!("Export failed: {e}"))
}

fn import_obj(path: &Path) -> Result<Vec<ModelingMesh>, String> {
    let source = fs::read_to_string(path).map_err(|e| format!("Cannot read OBJ: {e}"))?;
    let mut vertices = Vec::<macroquad::prelude::Vec3>::new();
    let mut meshes = Vec::<ModelingMesh>::new();
    let mut mesh = ModelingMesh::default(); mesh.vertices.clear(); mesh.faces.clear();
    for (line_no, raw) in source.lines().enumerate() {
        let mut parts = raw.split_whitespace();
        match parts.next().unwrap_or("") {
            "o" | "g" if !mesh.faces.is_empty() => { meshes.push(mesh); mesh=ModelingMesh::default(); mesh.vertices.clear(); mesh.faces.clear(); }
            "v" => {
                let values: Result<Vec<f32>,_> = parts.take(3).map(str::parse).collect();
                let values=values.map_err(|_| format!("Invalid vertex at line {}",line_no+1))?;
                if values.len()!=3 || values.iter().any(|v| !v.is_finite()) { return Err(format!("Invalid vertex at line {}",line_no+1)); }
                vertices.push(vec3(values[0],values[1],values[2]));
            }
            "f" => {
                let mut face=Vec::new();
                for token in parts {
                    let raw_index: isize=token.split('/').next().unwrap_or("").parse().map_err(|_| format!("Invalid face at line {}",line_no+1))?;
                    let index=if raw_index>0 { raw_index as usize-1 } else if raw_index<0 { vertices.len().checked_sub(raw_index.unsigned_abs()).ok_or_else(|| format!("Face index out of range at line {}",line_no+1))? } else { return Err(format!("Invalid zero index at line {}",line_no+1)); };
                    let point=*vertices.get(index).ok_or_else(|| format!("Face index out of range at line {}",line_no+1))?;
                    let local=mesh.vertices.iter().position(|v| *v==point).unwrap_or_else(|| { mesh.vertices.push(point); mesh.vertices.len()-1 });
                    face.push(local);
                }
                if face.len()>=3 { mesh.faces.push(face); }
            }
            _ => {}
        }
    }
    if !mesh.faces.is_empty() { meshes.push(mesh); }
    if meshes.is_empty() && !vertices.is_empty() {
        return Err(String::from("OBJ contains vertices but no polygon faces."));
    }
    Ok(meshes)
}

fn import_mesh(path: &Path) -> Result<Vec<ModelingMesh>, String> {
    match path.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "obj" => import_obj(path),
        "stl" => crate::stl::import_stl(path),
        "ply" => crate::ply::import_ply(path),
        _ => Err(String::from("Unsupported mesh format. Choose OBJ, STL or ASCII PLY.")),
    }
}

fn export_mesh(objects: &[ModelingMesh], path: &Path) -> Result<(), String> {
    match path.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "stl" => crate::stl::export_stl(objects, path),
        "ply" => crate::ply::export_ply(objects, path),
        "obj" | "" => export_obj(objects, path),
        _ => Err(String::from("Unsupported export format. Use .obj, .stl or .ply.")),
    }
}

/// Import mesh bytes received from Android's document picker.
pub fn import_mesh_bytes(bytes: &[u8], display_name: &str) -> Result<Vec<ModelingMesh>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let extension = Path::new(display_name).extension().and_then(|value| value.to_str())
        .unwrap_or("").to_ascii_lowercase();
    if !matches!(extension.as_str(), "obj" | "stl" | "ply") {
        return Err(String::from("Unsupported mesh format. Choose OBJ, STL or ASCII PLY."));
    }
    let path = std::env::temp_dir().join(format!(
        "maverick8c-import-{}-{}.{}",
        std::process::id(), NEXT_FILE.fetch_add(1, Ordering::Relaxed), extension
    ));
    fs::write(&path, bytes).map_err(|error| format!("Cannot stage imported document: {error}"))?;
    let result = import_mesh(&path);
    let _ = fs::remove_file(&path);
    result
}

/// Serialize a mesh to bytes for Android's ACTION_CREATE_DOCUMENT flow.
pub fn export_mesh_bytes(objects: &[ModelingMesh], display_name: &str) -> Result<Vec<u8>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let extension = Path::new(display_name).extension().and_then(|value| value.to_str())
        .unwrap_or("").to_ascii_lowercase();
    if !matches!(extension.as_str(), "obj" | "stl" | "ply") {
        return Err(String::from("Unsupported export format. Use .obj, .stl or .ply."));
    }
    let path = std::env::temp_dir().join(format!(
        "maverick8c-export-{}-{}.{}",
        std::process::id(), NEXT_FILE.fetch_add(1, Ordering::Relaxed), extension
    ));
    export_mesh(objects, &path)?;
    let result = fs::read(&path).map_err(|error| format!("Cannot read exported mesh: {error}"));
    let _ = fs::remove_file(&path);
    result
}
