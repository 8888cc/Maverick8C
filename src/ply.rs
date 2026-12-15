use crate::modeling::ModelingMesh;
use macroquad::prelude::vec3;
use std::fs;
use std::path::Path;

const MAX_ELEMENTS: usize = 2_000_000;

#[derive(Clone)]
struct ScalarProperty {
    name: String,
}

#[derive(Clone)]
enum Property {
    Scalar(ScalarProperty),
    List { name: String },
}

pub fn import_ply(path: &Path) -> Result<Vec<ModelingMesh>, String> {
    let source = fs::read_to_string(path).map_err(|error| format!("Cannot read ASCII PLY: {error}"))?;
    import_ascii(&source)
}

fn import_ascii(source: &str) -> Result<Vec<ModelingMesh>, String> {
    let mut lines = source.lines();
    if lines.next().map(str::trim) != Some("ply") {
        return Err(String::from("Not a PLY file."));
    }

    let mut format_ascii = false;
    let mut vertex_count = None;
    let mut face_count = 0usize;
    let mut current_element = String::new();
    let mut vertex_properties = Vec::<Property>::new();
    let mut face_properties = Vec::<Property>::new();
    let mut ended_header = false;

    for line in lines.by_ref() {
        let mut parts = line.split_whitespace();
        match parts.next().unwrap_or("") {
            "format" => {
                format_ascii = parts.next() == Some("ascii") && parts.next() == Some("1.0");
                if !format_ascii {
                    return Err(String::from("Only ASCII PLY 1.0 is currently supported."));
                }
            }
            "element" => {
                current_element = parts.next().unwrap_or("").to_string();
                let count: usize = parts.next().ok_or("Invalid PLY element count.")?
                    .parse().map_err(|_| String::from("Invalid PLY element count."))?;
                if count > MAX_ELEMENTS {
                    return Err(String::from("PLY element count exceeds the 2,000,000 item limit."));
                }
                match current_element.as_str() {
                    "vertex" => vertex_count = Some(count),
                    "face" => face_count = count,
                    _ => {}
                }
            }
            "property" => {
                let kind = parts.next().unwrap_or("");
                let property = if kind == "list" {
                    let _count_type = parts.next();
                    let _item_type = parts.next();
                    let name = parts.next().unwrap_or("").to_string();
                    Property::List { name }
                } else {
                    let name = parts.next().unwrap_or("").to_string();
                    Property::Scalar(ScalarProperty { name })
                };
                match current_element.as_str() {
                    "vertex" => vertex_properties.push(property),
                    "face" => face_properties.push(property),
                    _ => {}
                }
            }
            "end_header" => { ended_header = true; break; }
            _ => {}
        }
    }

    if !ended_header || !format_ascii {
        return Err(String::from("PLY header is incomplete or has an unsupported format."));
    }
    let vertex_count = vertex_count.ok_or_else(|| String::from("PLY has no vertex element."))?;
    let x_index = scalar_index(&vertex_properties, "x")?;
    let y_index = scalar_index(&vertex_properties, "y")?;
    let z_index = scalar_index(&vertex_properties, "z")?;
    let face_list_index = face_properties.iter().position(|property| {
        matches!(property, Property::List { name } if name == "vertex_indices" || name == "vertex_index")
    }).ok_or_else(|| String::from("PLY face element has no vertex_indices list."))?;

    let mut data_lines = lines.filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with("comment"));
    let mut mesh = ModelingMesh::default();
    mesh.vertices.clear();
    mesh.faces.clear();

    for vertex_number in 0..vertex_count {
        let line = data_lines.next().ok_or_else(|| format!("PLY ended before vertex {}.", vertex_number + 1))?;
        let values: Vec<&str> = line.split_whitespace().collect();
        let parse = |index: usize| -> Result<f32, String> {
            values.get(index).ok_or_else(|| format!("Missing vertex coordinate on vertex {}.", vertex_number + 1))?
                .parse::<f32>().map_err(|_| format!("Invalid vertex coordinate on vertex {}.", vertex_number + 1))
        };
        let point = vec3(parse(x_index)?, parse(y_index)?, parse(z_index)?);
        if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
            return Err(format!("Non-finite PLY vertex {}.", vertex_number + 1));
        }
        mesh.vertices.push(point);
    }

    for face_number in 0..face_count {
        let line = data_lines.next().ok_or_else(|| format!("PLY ended before face {}.", face_number + 1))?;
        let values: Vec<&str> = line.split_whitespace().collect();
        let mut cursor = 0usize;
        let mut face = None;
        for (property_index, property) in face_properties.iter().enumerate() {
            match property {
                Property::Scalar(_) => {
                    if cursor >= values.len() { return Err(format!("Invalid PLY face {}.", face_number + 1)); }
                    cursor += 1;
                }
                Property::List { .. } => {
                    let count: usize = values.get(cursor).ok_or_else(|| format!("Invalid PLY face {}.", face_number + 1))?
                        .parse().map_err(|_| format!("Invalid PLY face {}.", face_number + 1))?;
                    cursor += 1;
                    if count > MAX_ELEMENTS || cursor + count > values.len() {
                        return Err(format!("Invalid or oversized PLY face {}.", face_number + 1));
                    }
                    let mut indices = Vec::with_capacity(count);
                    for token in &values[cursor..cursor + count] {
                        let index: usize = token.parse().map_err(|_| format!("Invalid index in PLY face {}.", face_number + 1))?;
                        if index >= mesh.vertices.len() {
                            return Err(format!("PLY face {} references a missing vertex.", face_number + 1));
                        }
                        indices.push(index);
                    }
                    if property_index == face_list_index { face = Some(indices); }
                    cursor += count;
                }
            }
        }
        if let Some(indices) = face {
            if indices.len() >= 3 { mesh.faces.push(indices); }
        }
    }

    if mesh.faces.is_empty() {
        return Err(String::from("PLY contains no polygon faces."));
    }
    Ok(vec![mesh])
}

fn scalar_index(properties: &[Property], name: &str) -> Result<usize, String> {
    properties.iter().position(|property| {
        matches!(property, Property::Scalar(ScalarProperty { name: property_name }) if property_name == name)
    }).ok_or_else(|| format!("PLY vertex data is missing the '{}' property.", name))
}

pub fn export_ply(objects: &[ModelingMesh], path: &Path) -> Result<(), String> {
    let mut vertices = Vec::new();
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for object in objects {
        let evaluated = object.evaluated();
        let base = vertices.len();
        for point in &evaluated.vertices {
            let point = vec3(point.x * object.scale.x, point.y * object.scale.y, point.z * object.scale.z);
            let (sx, cx) = object.rotation.x.sin_cos();
            let (sy, cy) = object.rotation.y.sin_cos();
            let (sz, cz) = object.rotation.z.sin_cos();
            let point = vec3(point.x, point.y * cx - point.z * sx, point.y * sx + point.z * cx);
            let point = vec3(point.x * cy + point.z * sy, point.y, -point.x * sy + point.z * cy);
            let point = vec3(point.x * cz - point.y * sz, point.x * sz + point.y * cz, point.z) + object.location;
            if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
                return Err(String::from("Cannot export non-finite vertex coordinates."));
            }
            vertices.push(point);
        }
        for face in &evaluated.faces {
            if face.len() >= 3 && face.iter().all(|index| *index < evaluated.vertices.len()) {
                faces.push(face.iter().map(|index| base + index).collect());
            }
        }
    }
    if vertices.is_empty() || faces.is_empty() {
        return Err(String::from("There is no mesh geometry to export."));
    }

    let mut output = format!(
        "ply\nformat ascii 1.0\ncomment Exported by Maverick-8C\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nelement face {}\nproperty list uchar int vertex_indices\nend_header\n",
        vertices.len(), faces.len()
    );
    for point in vertices {
        output.push_str(&format!("{:.7} {:.7} {:.7}\n", point.x, point.y, point.z));
    }
    for face in faces {
        output.push_str(&face.len().to_string());
        for index in face { output.push_str(&format!(" {}", index)); }
        output.push('\n');
    }
    let destination = if path.extension().and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ply")) {
        path.to_path_buf()
    } else {
        path.with_extension("ply")
    };
    fs::write(destination, output).map_err(|error| format!("PLY export failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_ascii_ply_with_reordered_vertex_properties() {
        let source = "ply\nformat ascii 1.0\nelement vertex 3\nproperty float z\nproperty float x\nproperty float y\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n0 1 0\n0 0 1\n3 0 1 2\n";
        let meshes = import_ascii(source).unwrap();
        assert_eq!(meshes[0].vertices.len(), 3);
        assert_eq!(meshes[0].faces, vec![vec![0, 1, 2]]);
    }

    #[test]
    fn rejects_binary_ply_instead_of_misreading_it() {
        let source = "ply\nformat binary_little_endian 1.0\nelement vertex 0\nend_header\n";
        assert!(import_ascii(source).is_err());
    }
}
