use macroquad::prelude::*;
use crate::ui::ViewportShading;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ComponentMode { Vertex, Edge, Face }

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
        }
    }
}

impl ModelingMesh {
    pub fn world_vertex(&self, index: usize) -> Vec3 {
        let mut p = self.vertices[index] * self.scale;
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

    pub fn draw(&self, edit_mode: bool, shading: ViewportShading) {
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
