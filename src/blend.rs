use crate::modeling::ModelingMesh;
use macroquad::prelude::{vec3, Vec3};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn blender_executable() -> String {
    std::env::var("BLENDER_BIN").unwrap_or_else(|_| "blender".to_string())
}

fn temp_base() -> PathBuf {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    std::env::temp_dir().join(format!("maverick8c_blend_{}_{}", std::process::id(), nonce))
}

fn run_blender(args: &[String]) -> Result<(), String> {
    let output = Command::new(blender_executable())
        .args(args)
        .output()
        .map_err(|error| format!("Could not start Blender. Install Blender or set BLENDER_BIN: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let details = if !stderr.trim().is_empty() { stderr } else { stdout };
        Err(format!("Blender exited with {}: {}", output.status, details.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")))
    }
}

fn quote_obj_name(index: usize) -> String { format!("MaverickObject_{index:03}") }

fn rotate_xyz(mut v: Vec3, r: Vec3) -> Vec3 {
    let (sx, cx) = r.x.sin_cos();
    let (sy, cy) = r.y.sin_cos();
    let (sz, cz) = r.z.sin_cos();
    v = vec3(v.x, v.y * cx - v.z * sx, v.y * sx + v.z * cx);
    v = vec3(v.x * cy + v.z * sy, v.y, -v.x * sy + v.z * cy);
    vec3(v.x * cz - v.y * sz, v.x * sz + v.y * cz, v.z)
}

fn write_obj(objects: &[ModelingMesh], path: &Path) -> Result<(), String> {
    let mut out = String::from("# Maverick-8C interchange mesh for Blender\n");
    let mut vertex_offset = 1usize;
    let mut mesh_count = 0usize;
    for (index, object) in objects.iter().enumerate() {
        let mesh = object.evaluated();
        if mesh.vertices.is_empty() || mesh.faces.is_empty() { continue; }
        out.push_str(&format!("o {}\n", quote_obj_name(index)));
        for vertex in &mesh.vertices {
            let scaled = vec3(vertex.x * object.scale.x, vertex.y * object.scale.y, vertex.z * object.scale.z);
            let world = rotate_xyz(scaled, object.rotation) + object.location;
            out.push_str(&format!("v {:.7} {:.7} {:.7}\n", world.x, world.y, world.z));
        }
        for face in &mesh.faces {
            if face.len() < 3 || face.iter().any(|i| *i >= mesh.vertices.len()) { continue; }
            out.push('f');
            for vertex in face { out.push_str(&format!(" {}", vertex_offset + vertex)); }
            out.push('\n');
        }
        vertex_offset += mesh.vertices.len();
        mesh_count += 1;
    }
    if mesh_count == 0 { return Err("There are no mesh faces to export.".into()); }
    fs::write(path, out).map_err(|error| format!("Could not write temporary OBJ: {error}"))
}

const IMPORT_OBJ_SCRIPT: &str = r#"
import bpy, sys
args = sys.argv[sys.argv.index("--") + 1:]
obj_path, blend_path = args[0], args[1]
bpy.ops.wm.read_factory_settings(use_empty=True)
if hasattr(bpy.ops.wm, "obj_import"):
    bpy.ops.wm.obj_import(filepath=obj_path)
else:
    try:
        bpy.ops.preferences.addon_enable(module="io_scene_obj")
    except Exception:
        pass
    bpy.ops.import_scene.obj(filepath=obj_path)
bpy.ops.wm.save_as_mainfile(filepath=blend_path)
"#;

const EXPORT_OBJ_SCRIPT: &str = r#"
import bpy, sys
args = sys.argv[sys.argv.index("--") + 1:]
obj_path = args[0]
if hasattr(bpy.ops.wm, "obj_export"):
    bpy.ops.wm.obj_export(filepath=obj_path, export_selected_objects=False)
else:
    try:
        bpy.ops.preferences.addon_enable(module="io_scene_obj")
    except Exception:
        pass
    bpy.ops.export_scene.obj(filepath=obj_path, use_selection=False)
"#;

/// Create a real Blender project. Requires Blender 3.6+ available as "blender"
/// or at the path configured by the BLENDER_BIN environment variable.
pub fn export_blend(objects: &[ModelingMesh], destination: &Path) -> Result<(), String> {
    let base = temp_base();
    let obj_path = base.with_extension("obj");
    let script_path = base.with_extension("py");
    let result = (|| {
        write_obj(objects, &obj_path)?;
        fs::write(&script_path, IMPORT_OBJ_SCRIPT).map_err(|e| format!("Could not prepare Blender script: {e}"))?;
        let args = vec![
            "--background".into(), "--factory-startup".into(), "--python".into(), script_path.to_string_lossy().into_owned(),
            "--".into(), obj_path.to_string_lossy().into_owned(), destination.to_string_lossy().into_owned(),
        ];
        run_blender(&args)
    })();
    let _ = fs::remove_file(obj_path);
    let _ = fs::remove_file(script_path);
    result
}

/// Convert a Blender project to editable Maverick meshes through Blender's OBJ exporter.
pub fn import_blend(source: &Path) -> Result<Vec<ModelingMesh>, String> {
    let base = temp_base();
    let obj_path = base.with_extension("obj");
    let script_path = base.with_extension("py");
    let result = (|| {
        fs::write(&script_path, EXPORT_OBJ_SCRIPT).map_err(|e| format!("Could not prepare Blender script: {e}"))?;
        let args = vec![
            "--background".into(), source.to_string_lossy().into_owned(), "--python".into(), script_path.to_string_lossy().into_owned(),
            "--".into(), obj_path.to_string_lossy().into_owned(),
        ];
        run_blender(&args)?;
        parse_obj(&fs::read_to_string(&obj_path).map_err(|e| format!("Blender did not produce an OBJ file: {e}"))?)
    })();
    let _ = fs::remove_file(obj_path);
    let _ = fs::remove_file(script_path);
    result
}

fn parse_obj(source: &str) -> Result<Vec<ModelingMesh>, String> {
    let mut global_vertices: Vec<Vec3> = Vec::new();
    let mut objects: Vec<ModelingMesh> = Vec::new();
    let mut local_maps: Vec<HashMap<usize, usize>> = Vec::new();
    let start_object = |objects: &mut Vec<ModelingMesh>, maps: &mut Vec<HashMap<usize, usize>>| {
        let mut mesh = ModelingMesh::default();
        mesh.vertices.clear();
        mesh.faces.clear();
        mesh.location = Vec3::ZERO;
        mesh.rotation = Vec3::ZERO;
        mesh.scale = Vec3::ONE;
        objects.push(mesh);
        maps.push(HashMap::new());
    };
    start_object(&mut objects, &mut local_maps);

    for (line_number, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let mut parts = line.split_whitespace();
        match parts.next().unwrap_or("") {
            "o" | "g" => {
                if objects.last().is_some_and(|m| !m.faces.is_empty()) {
                    start_object(&mut objects, &mut local_maps);
                }
            }
            "v" => {
                let values: Result<Vec<f32>, _> = parts.take(3).map(str::parse::<f32>).collect();
                let values = values.map_err(|_| format!("Invalid OBJ vertex at line {}", line_number + 1))?;
                if values.len() != 3 || values.iter().any(|v| !v.is_finite()) {
                    return Err(format!("Invalid OBJ vertex at line {}", line_number + 1));
                }
                global_vertices.push(vec3(values[0], values[1], values[2]));
            }
            "f" => {
                let mut face = Vec::new();
                let map = local_maps.last_mut().unwrap();
                for token in parts {
                    let index_text = token.split('/').next().unwrap_or("");
                    let raw_index: isize = index_text.parse().map_err(|_| format!("Invalid OBJ face at line {}", line_number + 1))?;
                    let global_index = if raw_index > 0 { raw_index as usize - 1 } else if raw_index < 0 {
                        global_vertices.len().checked_sub(raw_index.unsigned_abs()).ok_or_else(|| format!("OBJ index out of range at line {}", line_number + 1))?
                    } else { return Err(format!("OBJ indices are one-based at line {}", line_number + 1)); };
                    let vertex = *global_vertices.get(global_index).ok_or_else(|| format!("OBJ index out of range at line {}", line_number + 1))?;
                    let local_index = *map.entry(global_index).or_insert_with(|| {
                        let index = objects.last().unwrap().vertices.len();
                        objects.last_mut().unwrap().vertices.push(vertex);
                        index
                    });
                    face.push(local_index);
                }
                if face.len() >= 3 { objects.last_mut().unwrap().faces.push(face); }
            }
            _ => {}
        }
    }
    objects.retain(|mesh| !mesh.faces.is_empty());
    if objects.is_empty() { return Err("The Blender file contains no mesh faces.".into()); }
    Ok(objects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_obj_objects_and_negative_indices() {
        let obj = "o first\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\no second\nv 0 0 1\nv 1 0 1\nv 0 1 1\nf -3 -2 -1\n";
        let meshes = parse_obj(obj).unwrap();
        assert_eq!(meshes.len(), 2);
        assert_eq!(meshes[0].vertices.len(), 3);
        assert_eq!(meshes[1].faces[0], vec![0, 1, 2]);
    }
}
