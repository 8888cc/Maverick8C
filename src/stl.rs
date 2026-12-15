use crate::modeling::ModelingMesh;
use macroquad::prelude::{vec3, Vec3};
use std::fs;
use std::path::Path;

const MAX_TRIANGLES: usize = 2_000_000;

pub fn import_stl(path: &Path) -> Result<Vec<ModelingMesh>, String> {
    let bytes = fs::read(path).map_err(|error| format!("Cannot read STL: {error}"))?;
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        if count <= MAX_TRIANGLES && 84usize.checked_add(count.saturating_mul(50)) == Some(bytes.len()) {
            return import_binary(&bytes, count);
        }
    }
    let source = std::str::from_utf8(&bytes)
        .map_err(|_| String::from("STL is neither a valid binary STL nor UTF-8 ASCII STL."))?;
    import_ascii(source)
}

fn push_triangle(mesh: &mut ModelingMesh, a: Vec3, b: Vec3, c: Vec3) {
    let mut face = Vec::with_capacity(3);
    for point in [a, b, c] {
        let index = mesh.vertices.iter().position(|existing| *existing == point)
            .unwrap_or_else(|| {
                mesh.vertices.push(point);
                mesh.vertices.len() - 1
            });
        face.push(index);
    }
    if face[0] != face[1] && face[1] != face[2] && face[0] != face[2] {
        mesh.faces.push(face);
    }
}

fn valid_point(point: Vec3) -> bool {
    point.x.is_finite() && point.y.is_finite() && point.z.is_finite()
}

fn import_binary(bytes: &[u8], triangle_count: usize) -> Result<Vec<ModelingMesh>, String> {
    let mut mesh = ModelingMesh::default();
    mesh.vertices.clear();
    mesh.faces.clear();
    for index in 0..triangle_count {
        let start = 84 + index * 50 + 12;
        let mut points = [Vec3::ZERO; 3];
        for vertex in 0..3 {
            let offset = start + vertex * 12;
            let x = f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let y = f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
            let z = f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap());
            points[vertex] = vec3(x, y, z);
            if !valid_point(points[vertex]) {
                return Err(format!("STL contains a non-finite vertex in triangle {}.", index + 1));
            }
        }
        push_triangle(&mut mesh, points[0], points[1], points[2]);
    }
    if mesh.faces.is_empty() {
        return Err(String::from("STL contains no valid triangles."));
    }
    Ok(vec![mesh])
}

fn import_ascii(source: &str) -> Result<Vec<ModelingMesh>, String> {
    let mut mesh = ModelingMesh::default();
    mesh.vertices.clear();
    mesh.faces.clear();
    let mut triangle = Vec::with_capacity(3);
    for (line_index, line) in source.lines().enumerate() {
        let mut parts = line.split_whitespace();
        if parts.next() != Some("vertex") { continue; }
        let values: Result<Vec<f32>, _> = parts.take(3).map(str::parse).collect();
        let values = values.map_err(|_| format!("Invalid STL vertex on line {}.", line_index + 1))?;
        if values.len() != 3 {
            return Err(format!("Invalid STL vertex on line {}.", line_index + 1));
        }
        let point = vec3(values[0], values[1], values[2]);
        if !valid_point(point) {
            return Err(format!("Non-finite STL vertex on line {}.", line_index + 1));
        }
        triangle.push(point);
        if triangle.len() == 3 {
            push_triangle(&mut mesh, triangle[0], triangle[1], triangle[2]);
            triangle.clear();
            if mesh.faces.len() > MAX_TRIANGLES {
                return Err(String::from("STL exceeds the 2,000,000 triangle import limit."));
            }
        }
    }
    if !triangle.is_empty() {
        return Err(String::from("ASCII STL ends with an incomplete triangle."));
    }
    if mesh.faces.is_empty() {
        return Err(String::from("STL contains no valid triangles."));
    }
    Ok(vec![mesh])
}

fn transformed_vertex(object: &ModelingMesh, point: Vec3) -> Vec3 {
    let point = vec3(point.x * object.scale.x, point.y * object.scale.y, point.z * object.scale.z);
    let (sx, cx) = object.rotation.x.sin_cos();
    let (sy, cy) = object.rotation.y.sin_cos();
    let (sz, cz) = object.rotation.z.sin_cos();
    let point = vec3(point.x, point.y * cx - point.z * sx, point.y * sx + point.z * cx);
    let point = vec3(point.x * cy + point.z * sy, point.y, -point.x * sy + point.z * cy);
    vec3(point.x * cz - point.y * sz, point.x * sz + point.y * cz, point.z) + object.location
}

pub fn export_stl(objects: &[ModelingMesh], path: &Path) -> Result<(), String> {
    let mut triangles: Vec<[Vec3; 3]> = Vec::new();
    for object in objects {
        let evaluated = object.evaluated();
        for face in &evaluated.faces {
            if face.len() < 3 || face.iter().any(|index| *index >= evaluated.vertices.len()) {
                continue;
            }
            let first = transformed_vertex(object, evaluated.vertices[face[0]]);
            for index in 1..face.len() - 1 {
                let second = transformed_vertex(object, evaluated.vertices[face[index]]);
                let third = transformed_vertex(object, evaluated.vertices[face[index + 1]]);
                if valid_point(first) && valid_point(second) && valid_point(third) {
                    triangles.push([first, second, third]);
                    if triangles.len() > u32::MAX as usize {
                        return Err(String::from("STL export exceeds the binary format triangle limit."));
                    }
                }
            }
        }
    }
    if triangles.is_empty() {
        return Err(String::from("There is no mesh geometry to export."));
    }

    let mut output = Vec::with_capacity(84 + triangles.len() * 50);
    let mut header = [0u8; 80];
    let label = b"Maverick-8C binary STL export";
    header[..label.len()].copy_from_slice(label);
    output.extend_from_slice(&header);
    output.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        let normal = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]).normalize_or_zero();
        for value in [normal.x, normal.y, normal.z,
            triangle[0].x, triangle[0].y, triangle[0].z,
            triangle[1].x, triangle[1].y, triangle[1].z,
            triangle[2].x, triangle[2].y, triangle[2].z] {
            output.extend_from_slice(&value.to_le_bytes());
        }
        output.extend_from_slice(&0u16.to_le_bytes());
    }
    let destination = if path.extension().and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("stl")) {
        path.to_path_buf()
    } else {
        path.with_extension("stl")
    };
    fs::write(destination, output).map_err(|error| format!("STL export failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ascii_stl_triangle() {
        let source = "solid sample\n facet normal 0 0 1\n outer loop\n vertex 0 0 0\n vertex 1 0 0\n vertex 0 1 0\n endloop\n endfacet\nendsolid sample";
        let meshes = import_ascii(source).unwrap();
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].vertices.len(), 3);
        assert_eq!(meshes[0].faces.len(), 1);
    }

    #[test]
    fn rejects_incomplete_ascii_triangle() {
        let source = "solid sample\nvertex 0 0 0\nvertex 1 0 0";
        assert!(import_ascii(source).is_err());
    }
}
