use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ComponentMode { Vertex, Edge, Face }

pub struct ModelingMesh {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<Vec<usize>>,
    pub location: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub selected_face: usize,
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

    pub fn draw(&self, edit_mode: bool) {
        for (fi, face) in self.faces.iter().enumerate() {
            if face.len()<3 { continue; }
            let points: Vec<Vec3> = face.iter().map(|&i| self.world_vertex(i)).collect();
            let color = if edit_mode && fi==self.selected_face {
                Color::from_rgba(238,145,73,255)
            } else { Color::from_rgba(112,133,157,255) };
            let normal = (points[1] - points[0])
                .cross(points[2] - points[0])
                .normalize_or_zero();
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
            for i in 0..points.len() {
                draw_line_3d(points[i],points[(i+1)%points.len()],Color::from_rgba(24,29,36,255));
            }
        }
        if edit_mode {
            match self.component_mode {
                ComponentMode::Vertex => {
                    for i in 0..self.vertices.len() {
                        let p=self.world_vertex(i);
                        draw_sphere(p,0.045, None, if self.faces.get(self.selected_face).map_or(false,|f|f.contains(&i)){YELLOW}else{WHITE});
                    }
                },
                ComponentMode::Edge => {
                    for face in &self.faces {
                        for i in 0..face.len() {
                            let a=self.world_vertex(face[i]);
                            let b=self.world_vertex(face[(i+1)%face.len()]);
                            draw_line_3d(a,b,ORANGE);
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
}
