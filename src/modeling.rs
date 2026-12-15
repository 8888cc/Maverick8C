use macroquad::prelude::*;
use crate::ui::ViewportShading;
use crate::csg::{self, BooleanOperation};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ComponentMode { Vertex, Edge, Face }

#[derive(Clone, Debug)]
pub enum Modifier {
    Mirror { x: bool, y: bool, z: bool },
    Subdivision { levels: u8 },
    Boolean { operation: BooleanOperation, vertices: Vec<Vec3>, faces: Vec<Vec<usize>> },
    Bevel { width: f32, segments: u8 },
}

impl Modifier {
    pub fn label(&self) -> String {
        match self {
            Self::Mirror { x, y, z } => format!("Mirror [{}{}{}]", if *x {"X"} else {""}, if *y {"Y"} else {""}, if *z {"Z"} else {""}),
            Self::Subdivision { levels } => format!("Subdivision ({} level{})", levels, if *levels == 1 { "" } else { "s" }),
            Self::Boolean { operation, .. } => format!("Boolean ({})", match operation { BooleanOperation::Union => "Union", BooleanOperation::Difference => "Difference", BooleanOperation::Intersect => "Intersect" }),
            Self::Bevel { width, segments } => format!("Bevel ({:.2}, {} segments)", width, segments),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    pub head: Vec3,
    pub tail: Vec3,
    pub parent: Option<usize>,
    pub pose_rotation: f32,
}

#[derive(Clone, Debug)]
pub struct BoneWeight {
    pub bone: usize,
    pub weight: f32,
}

#[derive(Clone)]
pub struct ModelingMesh {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<Vec<usize>>,
    pub location: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub selected_face: usize,
    pub selected_vertex: Option<usize>,
    pub selected_edge: Option<(usize, usize)>,
    pub component_mode: ComponentMode,
    pub edit_selection: bool,
    pub modifiers: Vec<Modifier>,
    /// Skeleton bones stored in mesh-local coordinates.
    pub bones: Vec<Bone>,
    pub selected_bone: Option<usize>,
    /// Per-vertex normalized bone influences. Empty entries remain unskinned.
    pub vertex_weights: Vec<Vec<BoneWeight>>,
}

impl Default for ModelingMesh {
    fn default() -> Self {
        Self {
            vertices: vec![
                vec3(-1.,-1.,-1.), vec3(1.,-1.,-1.), vec3(1.,1.,-1.), vec3(-1.,1.,-1.),
                vec3(-1.,-1.,1.), vec3(1.,-1.,1.), vec3(1.,1.,1.), vec3(-1.,1.,1.),
            ],
            faces: vec![
                vec![0,3,2,1], vec![4,5,6,7], vec![0,1,5,4],
                vec![3,7,6,2], vec![0,4,7,3], vec![1,2,6,5],
            ],
            location: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            selected_face: 1,
            selected_vertex: None,
            selected_edge: None,
            component_mode: ComponentMode::Face,
            edit_selection: false,
            modifiers: Vec::new(),
            bones: Vec::new(),
            selected_bone: None,
            vertex_weights: Vec::new(),
        }
    }
}

impl ModelingMesh {
    /// Append a primitive to this mesh in local space. Used by Edit Mode's Add menu.
    pub fn append_primitive(&mut self, kind: u8) {
        let base = self.vertices.len();
        match kind {
            1 => {
                let cube = Self::default();
                self.vertices.extend(cube.vertices);
                self.faces.extend(cube.faces.into_iter().map(|face| face.into_iter().map(|i| i + base).collect()));
                self.selected_face = self.faces.len().saturating_sub(1);
            }
            2 => {
                self.vertices.extend([
                    vec3(-1.0, 0.0, -1.0), vec3(1.0, 0.0, -1.0),
                    vec3(1.0, 0.0, 1.0), vec3(-1.0, 0.0, 1.0),
                ]);
                self.faces.push(vec![base, base + 1, base + 2, base + 3]);
                self.selected_face = self.faces.len() - 1;
            }
            3 => {
                const RINGS: usize = 8;
                const SEGMENTS: usize = 12;
                self.vertices.push(vec3(0.0, 1.0, 0.0));
                for ring in 1..RINGS {
                    let phi = std::f32::consts::PI * ring as f32 / RINGS as f32;
                    for segment in 0..SEGMENTS {
                        let theta = std::f32::consts::TAU * segment as f32 / SEGMENTS as f32;
                        self.vertices.push(vec3(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()));
                    }
                }
                let bottom = self.vertices.len();
                self.vertices.push(vec3(0.0, -1.0, 0.0));
                for segment in 0..SEGMENTS {
                    let next = (segment + 1) % SEGMENTS;
                    self.faces.push(vec![base, base + 1 + segment, base + 1 + next]);
                }
                for ring in 0..(RINGS - 2) {
                    let first = base + 1 + ring * SEGMENTS;
                    let second = first + SEGMENTS;
                    for segment in 0..SEGMENTS {
                        let next = (segment + 1) % SEGMENTS;
                        self.faces.push(vec![first + segment, second + segment, second + next, first + next]);
                    }
                }
                let last_ring = base + 1 + (RINGS - 2) * SEGMENTS;
                for segment in 0..SEGMENTS {
                    let next = (segment + 1) % SEGMENTS;
                    self.faces.push(vec![last_ring + segment, bottom, last_ring + next]);
                }
                self.selected_face = self.faces.len().saturating_sub(1);
            }
            _ => return,
        }
        self.selected_vertex = None;
        self.selected_edge = None;
        self.component_mode = ComponentMode::Face;
        self.edit_selection = true;
    }

    /// Evaluate the non-destructive modifier stack into a renderable mesh copy.
    pub fn evaluated(&self) -> Self {
        let mut result = self.clone();
        for modifier in &self.modifiers {
            match modifier {
                Modifier::Mirror { x, y, z } => result.apply_mirror(*x, *y, *z),
                Modifier::Subdivision { levels } => {
                    for _ in 0..(*levels).clamp(1, 3) { result.subdivide_once(); }
                },
                Modifier::Boolean { operation, vertices, faces } => {
                    if let Some((new_vertices, new_faces)) = csg::apply(&result.vertices, &result.faces, vertices, faces, *operation) {
                        result.vertices = new_vertices;
                        result.faces = new_faces;
                        result.selected_face = 0;
                        result.selected_vertex = None;
                        result.selected_edge = None;
                    }
                }
                Modifier::Bevel { width, segments } => {
                    result.apply_bevel(*width, *segments);
                }
            }
        }
        result.modifiers.clear();
        result
    }

    pub fn toggle_mirror_x(&mut self) {
        if let Some(index) = self.modifiers.iter().position(|m| matches!(m, Modifier::Mirror { .. })) {
            self.modifiers.remove(index);
        } else {
            self.modifiers.push(Modifier::Mirror { x: true, y: false, z: false });
        }
    }

    pub fn toggle_subdivision(&mut self, levels: u8) {
        if let Some(index) = self.modifiers.iter().position(|m| matches!(m, Modifier::Subdivision { .. })) {
            self.modifiers.remove(index);
        } else {
            self.modifiers.push(Modifier::Subdivision { levels: levels.clamp(1, 3) });
        }
    }

    pub fn set_bevel(&mut self, width: f32, segments: u8) {
        let width = width.clamp(0.001, 0.49);
        let segments = segments.clamp(1, 8);
        if let Some(modifier) = self.modifiers.iter_mut().find(|m| matches!(m, Modifier::Bevel { .. })) {
            *modifier = Modifier::Bevel { width, segments };
        } else {
            self.modifiers.push(Modifier::Bevel { width, segments });
        }
    }

    pub fn toggle_bevel(&mut self) {
        if let Some(index) = self.modifiers.iter().position(|m| matches!(m, Modifier::Bevel { .. })) {
            self.modifiers.remove(index);
        } else {
            self.set_bevel(0.12, 2);
        }
    }

    pub fn adjust_bevel_width(&mut self, delta: f32) {
        if let Some(Modifier::Bevel { width, .. }) = self.modifiers.iter_mut().find(|m| matches!(m, Modifier::Bevel { .. })) {
            *width = (*width + delta).clamp(0.001, 0.49);
        }
    }

    pub fn cycle_bevel_segments(&mut self) {
        if let Some(Modifier::Bevel { width, segments }) = self.modifiers.iter_mut().find(|m| matches!(m, Modifier::Bevel { .. })) {
            *segments = if *segments >= 6 { 1 } else { *segments + 1 };
            *width = (*width).clamp(0.001, 0.49);
        }
    }

    fn apply_bevel(&mut self, width: f32, segments: u8) {
        if self.faces.len() < 4 || self.vertices.is_empty() { return; }
        let width = width.max(0.0001);
        let mut vertices = Vec::<Vec3>::new();
        let mut faces = Vec::<Vec<usize>>::new();
        let mut edge_owners = std::collections::HashMap::<(usize, usize), Vec<(usize, usize, Vec3, Vec3)>>::new();
        let mut corner_points = std::collections::HashMap::<usize, Vec<Vec3>>::new();

        for face in &self.faces {
            if face.len() < 3 { continue; }
            let face_center = face.iter().fold(Vec3::ZERO, |sum, &index| sum + self.vertices[index]) / face.len() as f32;
            let face_normal = (self.vertices[face[1]] - self.vertices[face[0]])
                .cross(self.vertices[face[2]] - self.vertices[face[0]]).normalize_or_zero();
            let mut inset_face = Vec::with_capacity(face.len() * 2);
            for i in 0..face.len() {
                let a = face[i];
                let b = face[(i + 1) % face.len()];
                let pa = self.vertices[a];
                let pb = self.vertices[b];
                let length = pa.distance(pb);
                if length <= 1.0e-6 { continue; }
                let d = width.min(length * 0.45);
                let edge_mid = (pa + pb) * 0.5;
                let inward = (face_center - edge_mid).normalize_or_zero();
                let near_a = pa.lerp(pb, d / length) + inward * d;
                let near_b = pb.lerp(pa, d / length) + inward * d;
                let ia = vertices.len(); vertices.push(near_a);
                let ib = vertices.len(); vertices.push(near_b);
                inset_face.push(ia); inset_face.push(ib);
                let key = (a.min(b), a.max(b));
                let (at_min, at_max) = if a < b { (ia, ib) } else { (ib, ia) };
                edge_owners.entry(key).or_default().push((at_min, at_max, inward, face_normal));
                corner_points.entry(a).or_default().push(near_a);
                corner_points.entry(b).or_default().push(near_b);
            }
            if inset_face.len() >= 3 { faces.push(inset_face); }
        }

        // Bridge the two face-side cuts of every manifold edge. Extra segments
        // provide a controllable rounded bevel profile.
        for (key, owners) in &edge_owners {
            if owners.len() != 2 { continue; }
            if owners[0].3.dot(owners[1].3).abs() > 0.999 { continue; }
            let (a0, b0, inward0, _) = owners[0];
            let (a1, b1, inward1, _) = owners[1];
            let count = segments.clamp(1, 8) as usize;
            let edge_a = self.vertices[key.0];
            let edge_b = self.vertices[key.1];
            let edge = (edge_b - edge_a).normalize_or_zero();
            let angle = edge.dot(inward0.cross(inward1)).atan2(inward0.dot(inward1));
            let d = width.min(edge_a.distance(edge_b) * 0.45);
            let mut previous = [a0, b0];
            for step in 1..=count {
                let t = step as f32 / count as f32;
                let next = if step == count {
                    [a1, b1]
                } else {
                    let radial = Quat::from_axis_angle(edge, angle * t) * inward0;
                    let pa = edge_a.lerp(edge_b, d / edge_a.distance(edge_b)) + radial * d;
                    let pb = edge_b.lerp(edge_a, d / edge_a.distance(edge_b)) + radial * d;
                    let ia = vertices.len(); vertices.push(pa);
                    let ib = vertices.len(); vertices.push(pb);
                    [ia, ib]
                };
                faces.push(vec![previous[0], previous[1], next[1], next[0]]);
                previous = next;
            }
        }

        // Close each original vertex with a cap made from its surrounding cuts.
        for (original, points) in corner_points {
            if points.len() < 3 { continue; }
            let center = self.vertices[original];
            let normal = points.iter().fold(Vec3::ZERO, |sum, p| sum + (*p - center).normalize_or_zero()).normalize_or_zero();
            let axis = (points[0] - center).normalize_or_zero();
            let tangent = normal.cross(axis).normalize_or_zero();
            let mut ordered = points;
            ordered.sort_by(|a, b| {
                let va = *a - center; let vb = *b - center;
                tangent.dot(va).atan2(axis.dot(va)).total_cmp(&tangent.dot(vb).atan2(axis.dot(vb)))
            });
            let mut cap = Vec::new();
            for point in ordered {
                let index = vertices.iter().position(|v| v.distance_squared(point) < 1.0e-10)
                    .unwrap_or_else(|| { let i = vertices.len(); vertices.push(point); i });
                if cap.last() != Some(&index) { cap.push(index); }
            }
            if cap.len() >= 3 { faces.push(cap); }
        }

        if !faces.is_empty() {
            self.vertices = vertices;
            self.faces = faces;
            self.selected_face = 0;
            self.selected_vertex = None;
            self.selected_edge = None;
        }
    }

    /// Add a Boolean modifier using the operand's current geometry in this object's local space.
    pub fn add_boolean_modifier(&mut self, operation: BooleanOperation, operand: &ModelingMesh) {
        let vertices = operand.vertices.iter().enumerate().map(|(index, _)| {
            let world = operand.world_vertex(index);
            let mut local = world - self.location;
            local = Quat::from_rotation_z(-self.rotation.z) * local;
            local = Quat::from_rotation_y(-self.rotation.y) * local;
            local = Quat::from_rotation_x(-self.rotation.x) * local;
            vec3(local.x / self.scale.x.max(0.0001), local.y / self.scale.y.max(0.0001), local.z / self.scale.z.max(0.0001))
        }).collect();
        self.modifiers.push(Modifier::Boolean { operation, vertices, faces: operand.faces.clone() });
    }

    fn apply_mirror(&mut self, x: bool, y: bool, z: bool) {
        if self.vertices.is_empty() || self.faces.is_empty() { return; }
        let axes = [x, y, z];
        let active: Vec<usize> = (0..3).filter(|axis| axes[*axis]).collect();
        if active.is_empty() { return; }
        let combinations = 1usize << active.len();
        let original_vertices = self.vertices.clone();
        let original_faces = self.faces.clone();
        let mut vertices = Vec::new();
        let mut faces = Vec::new();
        let mut lookup: std::collections::HashMap<(i32, i32, i32), usize> = std::collections::HashMap::new();

        for mask in 0..combinations {
            let mut mapping = vec![0usize; original_vertices.len()];
            for (index, vertex) in original_vertices.iter().enumerate() {
                let mut point = *vertex;
                for (bit, axis) in active.iter().enumerate() {
                    if mask & (1 << bit) != 0 { point[*axis] = -point[*axis]; }
                }
                let key = ((point.x * 100000.0).round() as i32,
                           (point.y * 100000.0).round() as i32,
                           (point.z * 100000.0).round() as i32);
                mapping[index] = *lookup.entry(key).or_insert_with(|| {
                    let next = vertices.len();
                    vertices.push(point);
                    next
                });
            }
            for face in &original_faces {
                let mut mirrored: Vec<usize> = face.iter().map(|&i| mapping[i]).collect();
                if mask.count_ones() % 2 == 1 { mirrored.reverse(); }
                if mirrored.windows(2).any(|pair| pair[0] == pair[1]) { continue; }
                faces.push(mirrored);
            }
        }
        self.vertices = vertices;
        self.faces = faces;
        self.selected_face = self.selected_face.min(self.faces.len().saturating_sub(1));
        self.selected_vertex = None;
        self.selected_edge = None;
    }

    /// Split each polygon into quads using shared edge midpoints and face centers.
    fn subdivide_once(&mut self) {
        if self.faces.is_empty() { return; }
        let old_vertices = self.vertices.clone();
        let old_faces = self.faces.clone();
        let mut vertices = old_vertices.clone();
        let mut edge_points: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
        let mut face_points = Vec::with_capacity(old_faces.len());

        for face in &old_faces {
            let center = face.iter().fold(Vec3::ZERO, |sum, &i| sum + old_vertices[i]) / face.len() as f32;
            face_points.push(vertices.len());
            vertices.push(center);
        }
        let mut faces = Vec::new();
        for (face_index, face) in old_faces.iter().enumerate() {
            if face.len() < 3 { continue; }
            let mut mids = Vec::with_capacity(face.len());
            for i in 0..face.len() {
                let a = face[i];
                let b = face[(i + 1) % face.len()];
                let key = (a.min(b), a.max(b));
                let midpoint = *edge_points.entry(key).or_insert_with(|| {
                    let index = vertices.len();
                    vertices.push((old_vertices[a] + old_vertices[b]) * 0.5);
                    index
                });
                mids.push(midpoint);
            }
            let center = face_points[face_index];
            for i in 0..face.len() {
                let previous = mids[(i + face.len() - 1) % face.len()];
                faces.push(vec![face[i], mids[i], center, previous]);
            }
        }
        self.vertices = vertices;
        self.faces = faces;
        self.selected_face = self.selected_face.min(self.faces.len().saturating_sub(1));
        self.selected_vertex = None;
        self.selected_edge = None;
    }

    /// Create a starter humanoid armature in this object's local space.
    /// Bone endpoints are kept in local coordinates so object transforms remain intact.
    pub fn add_humanoid_armature(&mut self) {
        self.bones = vec![
            Bone { name: "Root".into(), head: vec3(0.0, -0.95, 0.0), tail: vec3(0.0, -0.65, 0.0), parent: None, pose_rotation: 0.0 },
            Bone { name: "Spine".into(), head: vec3(0.0, -0.65, 0.0), tail: vec3(0.0, 0.15, 0.0), parent: Some(0), pose_rotation: 0.0 },
            Bone { name: "Neck".into(), head: vec3(0.0, 0.15, 0.0), tail: vec3(0.0, 0.38, 0.0), parent: Some(1), pose_rotation: 0.0 },
            Bone { name: "Head".into(), head: vec3(0.0, 0.38, 0.0), tail: vec3(0.0, 0.78, 0.0), parent: Some(2), pose_rotation: 0.0 },
            Bone { name: "UpperArm.L".into(), head: vec3(-0.08, 0.08, 0.0), tail: vec3(-0.55, -0.02, 0.0), parent: Some(1), pose_rotation: 0.0 },
            Bone { name: "Forearm.L".into(), head: vec3(-0.55, -0.02, 0.0), tail: vec3(-0.88, -0.25, 0.0), parent: Some(4), pose_rotation: 0.0 },
            Bone { name: "UpperArm.R".into(), head: vec3(0.08, 0.08, 0.0), tail: vec3(0.55, -0.02, 0.0), parent: Some(1), pose_rotation: 0.0 },
            Bone { name: "Forearm.R".into(), head: vec3(0.55, -0.02, 0.0), tail: vec3(0.88, -0.25, 0.0), parent: Some(6), pose_rotation: 0.0 },
            Bone { name: "Thigh.L".into(), head: vec3(-0.12, -0.55, 0.0), tail: vec3(-0.22, -1.05, 0.0), parent: Some(0), pose_rotation: 0.0 },
            Bone { name: "Shin.L".into(), head: vec3(-0.22, -1.05, 0.0), tail: vec3(-0.22, -1.48, 0.0), parent: Some(8), pose_rotation: 0.0 },
            Bone { name: "Thigh.R".into(), head: vec3(0.12, -0.55, 0.0), tail: vec3(0.22, -1.05, 0.0), parent: Some(0), pose_rotation: 0.0 },
            Bone { name: "Shin.R".into(), head: vec3(0.22, -1.05, 0.0), tail: vec3(0.22, -1.48, 0.0), parent: Some(10), pose_rotation: 0.0 },
        ];
        self.selected_bone = Some(1);
        self.auto_weights();
    }

    /// Assign up to two nearest bone influences to every vertex and normalize them.
    pub fn auto_weights(&mut self) {
        self.vertex_weights = self.vertices.iter().map(|point| {
            let mut distances: Vec<(usize, f32)> = self.bones.iter().enumerate().map(|(index, bone)| {
                let segment = bone.tail - bone.head;
                let t = ((*point - bone.head).dot(segment) / segment.length_squared().max(1.0e-8)).clamp(0.0, 1.0);
                (index, point.distance(bone.head + segment * t).max(0.015))
            }).collect();
            distances.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut influences: Vec<BoneWeight> = distances.into_iter().take(2).map(|(bone, distance)| BoneWeight { bone, weight: 1.0 / (distance * distance) }).collect();
            let total: f32 = influences.iter().map(|entry| entry.weight).sum();
            if total > 0.0 { for entry in &mut influences { entry.weight /= total; } }
            influences
        }).collect();
    }

    /// Paint the active bone's influence around the nearest surface hit by a viewport ray.
    /// Existing influences are blended, capped at four, and normalized after every stroke sample.
    pub fn paint_weight_ray(&mut self, origin: Vec3, direction: Vec3, radius: f32, strength: f32, erase: bool) -> bool {
        let Some(bone) = self.selected_bone.filter(|&i| i < self.bones.len()) else { return false; };
        let dir = direction.normalize_or_zero();
        if dir.length_squared() < 0.5 || self.faces.is_empty() { return false; }
        let mut nearest = f32::INFINITY;
        let mut hit = None;
        for face in &self.faces {
            if face.len() < 3 { continue; }
            let a = self.world_vertex(face[0]);
            for i in 1..face.len()-1 {
                if let Some(t) = ray_triangle(origin, dir, a, self.world_vertex(face[i]), self.world_vertex(face[i+1])) {
                    if t > 0.0 && t < nearest { nearest = t; hit = Some(origin + dir * t); }
                }
            }
        }
        let Some(center) = hit else { return false; };
        if self.vertex_weights.len() < self.vertices.len() { self.vertex_weights.resize_with(self.vertices.len(), Vec::new); }
        let radius = radius.clamp(0.03, 5.0);
        let strength = strength.clamp(0.01, 1.0);
        let mut changed = false;
        for index in 0..self.vertices.len() {
            let distance = self.world_vertex(index).distance(center);
            if distance > radius { continue; }
            let falloff = (1.0 - distance / radius).powi(2);
            let amount = (strength * falloff).clamp(0.0, 1.0);
            if amount <= 0.001 { continue; }
            let entries = &mut self.vertex_weights[index];
            let current = entries.iter().find(|entry| entry.bone == bone).map(|entry| entry.weight).unwrap_or(0.0);
            let next = if erase { current * (1.0 - amount) } else { current + (1.0 - current) * amount };
            entries.retain(|entry| entry.bone != bone);
            if next > 0.001 { entries.push(BoneWeight { bone, weight: next }); }
            entries.sort_by(|a, b| b.weight.total_cmp(&a.weight));
            entries.truncate(4);
            let total: f32 = entries.iter().map(|entry| entry.weight.max(0.0)).sum();
            if total > 1.0e-6 {
                for entry in entries.iter_mut() { entry.weight = entry.weight.max(0.0) / total; }
            }
            changed = true;
        }
        changed
    }

    /// Rotate the selected bone around its local head joint.
    pub fn rotate_selected_bone(&mut self, radians: f32) -> bool {
        let Some(index) = self.selected_bone.filter(|&i| i < self.bones.len()) else { return false; };
        self.bones[index].pose_rotation = (self.bones[index].pose_rotation + radians).clamp(-std::f32::consts::PI, std::f32::consts::PI);
        true
    }

    /// Select the closest bone segment hit by a viewport ray.
    pub fn pick_bone(&mut self, origin: Vec3, direction: Vec3) -> bool {
        let dir = direction.normalize_or_zero();
        if dir.length_squared() < 0.5 { return false; }
        let mut best = f32::INFINITY;
        let mut selected = None;
        for (index, bone) in self.bones.iter().enumerate() {
            let head = self.world_point(bone.head);
            let tail_local = bone.head + Quat::from_rotation_z(bone.pose_rotation) * (bone.tail - bone.head);
            let tail = self.world_point(tail_local);
            let (distance, depth) = ray_segment_distance(origin, dir, head, tail);
            let threshold = (depth * 0.018).clamp(0.07, 0.2);
            if depth > 0.0 && distance < threshold && depth < best {
                best = depth;
                selected = Some(index);
            }
        }
        self.selected_bone = selected;
        selected.is_some()
    }

    /// Extrude a connected child bone from the active bone's tail.
    pub fn extrude_selected_bone(&mut self) -> bool {
        let Some(parent) = self.selected_bone.filter(|&i| i < self.bones.len()) else { return false; };
        if self.bones.len() >= 512 { return false; }
        let source = &self.bones[parent];
        let head = source.tail;
        let mut direction = (source.tail - source.head).normalize_or_zero();
        if direction.length_squared() < 0.5 { direction = Vec3::Y; }
        let index = self.bones.len();
        self.bones.push(Bone {
            name: format!("Bone.{:03}", index),
            head,
            tail: head + direction * 0.5,
            parent: Some(parent),
            pose_rotation: 0.0,
        });
        self.selected_bone = Some(index);
        true
    }

    /// Remove the active bone and safely reconnect its children to its parent.
    pub fn delete_selected_bone(&mut self) -> bool {
        let Some(index) = self.selected_bone.filter(|&i| i < self.bones.len()) else { return false; };
        let parent = self.bones[index].parent;
        self.bones.remove(index);
        for influences in &mut self.vertex_weights {
            influences.retain(|entry| entry.bone != index);
            for entry in influences.iter_mut() { if entry.bone > index { entry.bone -= 1; } }
            let total: f32 = influences.iter().map(|entry| entry.weight).sum();
            if total > 1.0e-6 { for entry in influences { entry.weight /= total; } }
        }
        for bone in &mut self.bones {
            bone.parent = match bone.parent {
                Some(value) if value == index => parent.map(|p| if p > index { p - 1 } else { p }),
                Some(value) if value > index => Some(value - 1),
                other => other,
            };
        }
        self.selected_bone = if self.bones.is_empty() { None } else { Some(index.min(self.bones.len()-1)) };
        true
    }

    /// Translate both endpoints of the active bone in local coordinates.
    pub fn move_selected_bone(&mut self, axis: usize, amount: f32) -> bool {
        let Some(index) = self.selected_bone.filter(|&i| i < self.bones.len()) else { return false; };
        self.bones[index].head[axis] += amount;
        self.bones[index].tail[axis] += amount;
        true
    }

    fn world_point(&self, point: Vec3) -> Vec3 {
        let mut p = point * self.scale;
        p = Quat::from_rotation_x(self.rotation.x) * p;
        p = Quat::from_rotation_y(self.rotation.y) * p;
        p = Quat::from_rotation_z(self.rotation.z) * p;
        p + self.location
    }

    fn skinned_vertex(&self, index: usize) -> Vec3 {
        let source = self.vertices[index];
        let Some(influences) = self.vertex_weights.get(index) else { return source; };
        if influences.is_empty() { return source; }
        let mut result = Vec3::ZERO;
        let mut total = 0.0;
        for influence in influences {
            if let Some(bone) = self.bones.get(influence.bone) {
                let rotated = bone.head + Quat::from_rotation_z(bone.pose_rotation) * (source - bone.head);
                result += rotated * influence.weight;
                total += influence.weight;
            }
        }
        if total > 1.0e-6 { result / total } else { source }
    }

    pub fn world_vertex(&self, index: usize) -> Vec3 {
        let mut p = self.skinned_vertex(index) * self.scale;
        p = Quat::from_rotation_x(self.rotation.x) * p;
        p = Quat::from_rotation_y(self.rotation.y) * p;
        p = Quat::from_rotation_z(self.rotation.z) * p;
        p + self.location
    }

    pub fn face_normal(&self, face_index: usize) -> Vec3 {
        let face = &self.faces[face_index.min(self.faces.len().saturating_sub(1))];
        let a = self.vertices[face[0]];
        let b = self.vertices[face[1]];
        let c = self.vertices[face[2]];
        (b-a).cross(c-a).normalize_or_zero()
    }

    pub fn extrude_selected_face(&mut self, distance: f32) {
        if self.faces.is_empty() { return; }
        let face_index = self.selected_face.min(self.faces.len()-1);
        let original = self.faces.remove(face_index);
        let normal = {
            let a=self.vertices[original[0]];
            let b=self.vertices[original[1]];
            let c=self.vertices[original[2]];
            (b-a).cross(c-a).normalize_or_zero()
        };
        let mut cap = Vec::with_capacity(original.len());
        for &old in &original {
            let new_index=self.vertices.len();
            self.vertices.push(self.vertices[old] + normal * distance);
            cap.push(new_index);
        }
        for i in 0..original.len() {
            let next=(i+1)%original.len();
            self.faces.push(vec![original[i],original[next],cap[next],cap[i]]);
        }
        self.selected_face=self.faces.len();
        self.faces.push(cap);
    }

    /// Inset the selected polygon by moving a new inner loop toward its centroid.
    /// The original boundary is retained and connected to the inset loop with side faces.
    pub fn inset_selected_face(&mut self, amount: f32) {
        if self.faces.is_empty() { return; }
        let face_index = self.selected_face.min(self.faces.len() - 1);
        let outer = self.faces[face_index].clone();
        if outer.len() < 3 { return; }

        let center = outer.iter().fold(Vec3::ZERO, |sum, &index| sum + self.vertices[index])
            / outer.len() as f32;
        let factor = amount.clamp(0.01, 0.95);
        let inner: Vec<usize> = outer.iter().map(|&index| {
            let point = self.vertices[index].lerp(center, factor);
            let new_index = self.vertices.len();
            self.vertices.push(point);
            new_index
        }).collect();

        self.faces.remove(face_index);
        for i in 0..outer.len() {
            let next = (i + 1) % outer.len();
            self.faces.push(vec![outer[i], outer[next], inner[next], inner[i]]);
        }
        self.selected_face = self.faces.len();
        self.faces.push(inner);
        self.selected_vertex = None;
        self.selected_edge = None;
        self.component_mode = ComponentMode::Face;
        self.edit_selection = true;
    }

    /// Cut a continuous edge loop through connected quad faces.
    /// The selected edge seeds the loop; each crossed quad contributes its opposite edge.
    pub fn loop_cut_selected_edge(&mut self) -> bool {
        let Some((start_a, start_b)) = self.selected_edge else { return false; };
        if start_a >= self.vertices.len() || start_b >= self.vertices.len() || start_a == start_b { return false; }

        let edge_key = |a: usize, b: usize| (a.min(b), a.max(b));
        let mut crossed = std::collections::HashSet::<(usize, usize)>::new();
        let mut queue = std::collections::VecDeque::<(usize, usize)>::new();
        crossed.insert(edge_key(start_a, start_b));
        queue.push_back(edge_key(start_a, start_b));

        while let Some((edge_a, edge_b)) = queue.pop_front() {
            for face in &self.faces {
                if face.len() != 4 { continue; }
                for i in 0..4 {
                    if edge_key(face[i], face[(i + 1) % 4]) == (edge_a, edge_b) {
                        let opposite = edge_key(face[(i + 2) % 4], face[(i + 3) % 4]);
                        if crossed.insert(opposite) { queue.push_back(opposite); }
                    }
                }
            }
        }

        let affected = self.faces.iter().filter(|face| {
            face.len() == 4 && (0..4).filter(|&i| crossed.contains(&edge_key(face[i], face[(i + 1) % 4]))).count() == 2
        }).count();
        if affected == 0 { return false; }

        let mut midpoint_indices = std::collections::HashMap::<(usize, usize), usize>::new();
        let mut new_vertices = self.vertices.clone();
        for &(a, b) in &crossed {
            let index = new_vertices.len();
            new_vertices.push((self.vertices[a] + self.vertices[b]) * 0.5);
            midpoint_indices.insert((a, b), index);
        }

        let mut new_faces = Vec::<Vec<usize>>::new();
        let mut first_new_face = None;
        for face in &self.faces {
            if face.len() != 4 {
                new_faces.push(face.clone());
                continue;
            }
            let cut_edges: Vec<usize> = (0..4)
                .filter(|&i| crossed.contains(&edge_key(face[i], face[(i + 1) % 4])))
                .collect();
            if cut_edges.len() != 2 {
                new_faces.push(face.clone());
                continue;
            }

            // Insert shared edge midpoints into the face boundary, then split the
            // boundary into the two paths between the midpoint pair.
            let mut boundary = Vec::<usize>::new();
            for i in 0..4 {
                boundary.push(face[i]);
                if let Some(&mid) = midpoint_indices.get(&edge_key(face[i], face[(i + 1) % 4])) {
                    boundary.push(mid);
                }
            }
            let cuts: Vec<usize> = boundary.iter().enumerate()
                .filter_map(|(i, &v)| midpoint_indices.values().any(|&mid| mid == v).then_some(i))
                .collect();
            if cuts.len() != 2 {
                new_faces.push(face.clone());
                continue;
            }
            let (a, b) = (cuts[0], cuts[1]);
            let mut first = Vec::new();
            let mut i = a;
            loop {
                first.push(boundary[i]);
                if i == b { break; }
                i = (i + 1) % boundary.len();
            }
            let mut second = Vec::new();
            i = b;
            loop {
                second.push(boundary[i]);
                if i == a { break; }
                i = (i + 1) % boundary.len();
            }
            if first.len() >= 3 && second.len() >= 3 {
                if first_new_face.is_none() { first_new_face = Some(new_faces.len()); }
                new_faces.push(first);
                new_faces.push(second);
            } else {
                new_faces.push(face.clone());
            }
        }

        if new_faces.len() == self.faces.len() { return false; }
        self.vertices = new_vertices;
        self.faces = new_faces;
        self.selected_face = first_new_face.unwrap_or(0).min(self.faces.len().saturating_sub(1));
        self.selected_vertex = None;
        self.selected_edge = None;
        self.component_mode = ComponentMode::Face;
        self.edit_selection = true;
        true
    }

    pub fn cycle_face(&mut self) {
        if !self.faces.is_empty() { self.selected_face=(self.selected_face+1)%self.faces.len(); }
    }

    // Select the closest visible component intersected by a camera ray.
    pub fn pick_component(&mut self, origin: Vec3, direction: Vec3) -> bool {
        let dir = direction.normalize_or_zero();
        if dir.length_squared() < 0.5 { return false; }
        self.selected_vertex = None;
        self.selected_edge = None;
        let mut best_t = f32::INFINITY;
        let mut best_face = None;

        for (fi, face) in self.faces.iter().enumerate() {
            if face.len() < 3 { continue; }
            let a = self.world_vertex(face[0]);
            for i in 1..face.len()-1 {
                let b = self.world_vertex(face[i]);
                let c = self.world_vertex(face[i+1]);
                if let Some(t) = ray_triangle(origin, dir, a, b, c) {
                    if t < best_t { best_t = t; best_face = Some(fi); }
                }
            }
        }
        if let Some(fi) = best_face {
            self.selected_face = fi;
        } else {
            return false;
        }

        match self.component_mode {
            ComponentMode::Face => {}
            ComponentMode::Vertex => {
                let threshold = (best_t * 0.025).clamp(0.07, 0.22);
                let mut nearest = None;
                let mut nearest_d = threshold;
                for i in 0..self.vertices.len() {
                    let p = self.world_vertex(i);
                    let t = (p-origin).dot(dir).max(0.0);
                    let d = (p-(origin+dir*t)).length();
                    if t <= best_t + threshold && d < nearest_d {
                        nearest = Some(i); nearest_d = d;
                    }
                }
                self.selected_vertex = nearest;
            }
            ComponentMode::Edge => {
                let threshold = (best_t * 0.02).clamp(0.06, 0.18);
                let mut nearest = None;
                let mut nearest_d = threshold;
                for face in &self.faces {
                    for i in 0..face.len() {
                        let a = self.world_vertex(face[i]);
                        let b = self.world_vertex(face[(i+1)%face.len()]);
                        let (d, t) = ray_segment_distance(origin, dir, a, b);
                        if t <= best_t + threshold && d < nearest_d {
                            let mut edge = (face[i], face[(i+1)%face.len()]);
                            if edge.0 > edge.1 { edge = (edge.1, edge.0); }
                            nearest = Some(edge); nearest_d = d;
                        }
                    }
                }
                self.selected_edge = nearest;
            }
        }
        true
    }

    pub fn draw(&self, edit_mode: bool, shading: ViewportShading, weight_paint_mode: bool) {
        for (fi, face) in self.faces.iter().enumerate() {
            if face.len()<3 { continue; }
            let points: Vec<Vec3> = face.iter().map(|&i| self.world_vertex(i)).collect();
            let normal = (points[1] - points[0])
                .cross(points[2] - points[0])
                .normalize_or_zero();
            let selected = edit_mode && fi == self.selected_face;
            let mut color = if selected {
                Color::from_rgba(238,145,73,255)
            } else { Color::from_rgba(112,133,157,255) };
            if weight_paint_mode {
                let mut influence = 0.0;
                let mut count = 0.0;
                if let Some(active) = self.selected_bone {
                    for &vertex in face {
                        if let Some(entries) = self.vertex_weights.get(vertex) {
                            influence += entries.iter().find(|entry| entry.bone == active).map(|entry| entry.weight).unwrap_or(0.0);
                            count += 1.0;
                        }
                    }
                }
                let value = if count > 0.0 { (influence / count).clamp(0.0, 1.0) } else { 0.0 };
                color = Color::new(0.08 + value * 0.92, 0.12 + (1.0 - (value - 0.5).abs() * 2.0).max(0.0) * 0.18, 0.95 - value * 0.88, 1.0);
            }
            if shading == ViewportShading::MaterialPreview && !selected {
                let light = vec3(-0.45, 0.82, 0.35).normalize();
                let illumination = (0.28 + 0.72 * normal.dot(light).max(0.0)).clamp(0.0, 1.0);
                color = Color::new(color.r * illumination, color.g * illumination, color.b * illumination, 1.0);
            } else if shading == ViewportShading::Textured && !selected {
                let center = points.iter().copied().fold(Vec3::ZERO, |sum, point| sum + point) / points.len() as f32;
                let checker = (center.x.floor() as i32 + center.y.floor() as i32 + center.z.floor() as i32).rem_euclid(2) == 0;
                color = if checker { Color::from_rgba(164, 184, 204, 255) } else { Color::from_rgba(83, 105, 132, 255) };
                let light = vec3(-0.45, 0.82, 0.35).normalize();
                let illumination = (0.35 + 0.65 * normal.dot(light).max(0.0)).clamp(0.0, 1.0);
                color = Color::new(color.r * illumination, color.g * illumination, color.b * illumination, 1.0);
            }
            if shading != ViewportShading::Wireframe {
                let mut vertices = Vec::with_capacity(points.len());
                for point in &points {
                    vertices.push(Vertex {
                        position: *point,
                        uv: Vec2::ZERO,
                        color: color.into(),
                        normal: normal.extend(0.0),
                    });
                }
                let mut indices = Vec::with_capacity((points.len() - 2) * 3);
                for i in 1..points.len()-1 {
                    indices.extend_from_slice(&[0u16, i as u16, (i + 1) as u16]);
                }
                draw_mesh(&Mesh { vertices, indices, texture: None });
            }
            for i in 0..points.len() {
                let edge = (face[i], face[(i+1)%face.len()]);
                let selected = self.selected_edge.map_or(false, |e| {
                    (edge.0.min(edge.1), edge.0.max(edge.1)) == e
                });
                draw_line_3d(points[i],points[(i+1)%points.len()],
                    if edit_mode && selected { YELLOW } else if shading == ViewportShading::Wireframe { Color::from_rgba(205, 215, 226, 255) } else { Color::from_rgba(24,29,36,255) });
            }
        }
        // Armature overlay: octahedral-style bone lines and visible joint handles.
        for (index, bone) in self.bones.iter().enumerate() {
            let head = self.world_point(bone.head);
            let tail_local = bone.head + Quat::from_rotation_z(bone.pose_rotation) * (bone.tail - bone.head);
            let tail = self.world_point(tail_local);
            let color = if self.selected_bone == Some(index) { YELLOW } else { Color::from_rgba(90, 190, 255, 255) };
            draw_line_3d(head, tail, color);
            draw_sphere(head, if self.selected_bone == Some(index) { 0.065 } else { 0.045 }, None, color);
            draw_sphere(tail, if self.selected_bone == Some(index) { 0.075 } else { 0.055 }, None, color);
        }
        if edit_mode {
            match self.component_mode {
                ComponentMode::Vertex => {
                    for i in 0..self.vertices.len() {
                        let p=self.world_vertex(i);
                        draw_sphere(p,0.055, None, if self.selected_vertex == Some(i) { YELLOW } else { WHITE });
                    }
                },
                ComponentMode::Edge => {
                    for face in &self.faces {
                        for i in 0..face.len() {
                            let a=self.world_vertex(face[i]);
                            let b=self.world_vertex(face[(i+1)%face.len()]);
                            let mut edge=(face[i],face[(i+1)%face.len()]);
                            if edge.0>edge.1 { edge=(edge.1,edge.0); }
                            let color=if self.selected_edge==Some(edge) { YELLOW } else { ORANGE };
                            draw_line_3d(a,b,color);
                        }
                    }
                },
                ComponentMode::Face => {}
            }
        }
    }

    pub fn translate(&mut self, axis: usize, amount: f32) { self.location[axis]+=amount; }
    pub fn rotate(&mut self, axis: usize, amount: f32) { self.rotation[axis]+=amount; }
    pub fn scale_by(&mut self, amount: f32) {
        self.scale=(self.scale*amount).clamp(Vec3::splat(0.01),Vec3::splat(100.0));
    }

    pub fn scale_axis(&mut self, axis: usize, amount: f32) {
        self.scale[axis] = (self.scale[axis] * amount).clamp(0.01, 100.0);
    }
}


fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1=b-a; let e2=c-a; let h=dir.cross(e2); let det=e1.dot(h);
    if det.abs()<1e-6 { return None; }
    let inv=1.0/det; let s=origin-a; let u=inv*s.dot(h);
    if !(0.0..=1.0).contains(&u) { return None; }
    let q=s.cross(e1); let v=inv*dir.dot(q);
    if v<0.0 || u+v>1.0 { return None; }
    let t=inv*e2.dot(q);
    if t>1e-5 { Some(t) } else { None }
}

fn ray_segment_distance(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3) -> (f32, f32) {
    let v=b-a; let w=origin-a; let c=v.dot(v); let d=dir.dot(v);
    let e=dir.dot(w); let f=v.dot(w); let denom=(c-d*d).max(1e-8);
    let seg_t=((f-d*e)/denom).clamp(0.0,1.0);
    let ray_t=(d*seg_t-e).max(0.0);
    let on_ray=origin+dir*ray_t; let on_seg=a+v*seg_t;
    ((on_ray-on_seg).length(), ray_t)
}

#[cfg(test)]
mod weight_paint_tests {
    use super::*;

    #[test]
    fn paint_and_erase_keep_vertex_weights_normalized() {
        let mut mesh = ModelingMesh::default();
        mesh.add_humanoid_armature();
        mesh.selected_bone = Some(1);
        let origin = vec3(0.0, 0.0, 5.0);
        let direction = vec3(0.0, 0.0, -1.0);

        assert!(mesh.paint_weight_ray(origin, direction, 4.0, 0.6, false));
        assert_eq!(mesh.vertex_weights.len(), mesh.vertices.len());
        for entries in &mesh.vertex_weights {
            assert!(entries.len() <= 4);
            if !entries.is_empty() {
                let total: f32 = entries.iter().map(|entry| entry.weight).sum();
                assert!((total - 1.0).abs() < 1.0e-4);
                assert!(entries.iter().all(|entry| entry.weight.is_finite() && (0.0..=1.0).contains(&entry.weight)));
            }
        }

        assert!(mesh.paint_weight_ray(origin, direction, 4.0, 0.6, true));
        for entries in &mesh.vertex_weights {
            assert!(entries.len() <= 4);
            if !entries.is_empty() {
                let total: f32 = entries.iter().map(|entry| entry.weight).sum();
                assert!((total - 1.0).abs() < 1.0e-4);
            }
        }
    }
}
