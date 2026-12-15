use macroquad::prelude::Vec3;

const EPSILON: f32 = 1.0e-5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BooleanOperation { Union, Difference, Intersect }

#[derive(Clone)]
struct Polygon { vertices: Vec<Vec3>, plane: Plane }
#[derive(Clone, Copy)]
struct Plane { normal: Vec3, w: f32 }
#[derive(Clone)]
struct Node {
    plane: Option<Plane>,
    polygons: Vec<Polygon>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}

impl Polygon {
    fn new(vertices: Vec<Vec3>) -> Option<Self> {
        if vertices.len() < 3 { return None; }
        let normal = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]).normalize_or_zero();
        if normal.length_squared() < 0.5 { return None; }
        Some(Self { plane: Plane { normal, w: normal.dot(vertices[0]) }, vertices })
    }
    fn flip(&mut self) { self.vertices.reverse(); self.plane.flip(); }
}
impl Plane {
    fn flip(&mut self) { self.normal = -self.normal; self.w = -self.w; }
    fn split(&self, polygon: Polygon, coplanar_front: &mut Vec<Polygon>, coplanar_back: &mut Vec<Polygon>, front: &mut Vec<Polygon>, back: &mut Vec<Polygon>) {
        const COPLANAR: i32 = 0; const FRONT: i32 = 1; const BACK: i32 = 2; const SPANNING: i32 = 3;
        let mut polygon_type = 0;
        let mut types = Vec::with_capacity(polygon.vertices.len());
        for v in &polygon.vertices {
            let t = self.normal.dot(*v) - self.w;
            let ty = if t < -EPSILON { BACK } else if t > EPSILON { FRONT } else { COPLANAR };
            polygon_type |= ty; types.push(ty);
        }
        match polygon_type {
            COPLANAR => if self.normal.dot(polygon.plane.normal) > 0.0 { coplanar_front.push(polygon) } else { coplanar_back.push(polygon) },
            FRONT => front.push(polygon),
            BACK => back.push(polygon),
            SPANNING => {
                let mut f = Vec::new(); let mut b = Vec::new();
                for i in 0..polygon.vertices.len() {
                    let j = (i + 1) % polygon.vertices.len();
                    let ti = types[i]; let tj = types[j];
                    let vi = polygon.vertices[i]; let vj = polygon.vertices[j];
                    if ti != BACK { f.push(vi); }
                    if ti != FRONT { b.push(vi); }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj - vi);
                        if denom.abs() > EPSILON {
                            let t = (self.w - self.normal.dot(vi)) / denom;
                            let v = vi + (vj - vi) * t;
                            f.push(v); b.push(v);
                        }
                    }
                }
                if let Some(p) = Polygon::new(f) { front.push(p); }
                if let Some(p) = Polygon::new(b) { back.push(p); }
            }
            _ => {}
        }
    }
}
impl Node {
    fn new() -> Self { Self { plane: None, polygons: Vec::new(), front: None, back: None } }
    fn from_polygons(polygons: Vec<Polygon>) -> Self { let mut n = Self::new(); n.build(polygons); n }
    fn invert(&mut self) {
        for p in &mut self.polygons { p.flip(); }
        if let Some(p) = &mut self.plane { p.flip(); }
        if let Some(n) = &mut self.front { n.invert(); }
        if let Some(n) = &mut self.back { n.invert(); }
        std::mem::swap(&mut self.front, &mut self.back);
    }
    fn all_polygons(&self) -> Vec<Polygon> {
        let mut out = self.polygons.clone();
        if let Some(n) = &self.front { out.extend(n.all_polygons()); }
        if let Some(n) = &self.back { out.extend(n.all_polygons()); }
        out
    }
    fn clip_polygons(&self, polygons: Vec<Polygon>) -> Vec<Polygon> {
        let Some(plane) = self.plane else { return polygons; };
        let mut coplanar_front = Vec::new(); let mut coplanar_back = Vec::new();
        let mut front = Vec::new(); let mut back = Vec::new();
        for p in polygons { plane.split(p, &mut coplanar_front, &mut coplanar_back, &mut front, &mut back); }
        coplanar_front.extend(front);
        let mut front = coplanar_front;
        if let Some(n) = &self.front { front = n.clip_polygons(front); }
        coplanar_back.extend(back);
        let mut back = coplanar_back;
        if let Some(n) = &self.back { back = n.clip_polygons(back); } else { back.clear(); }
        front.extend(back); front
    }
    fn clip_to(&mut self, other: &Node) {
        self.polygons = other.clip_polygons(std::mem::take(&mut self.polygons));
        if let Some(n) = &mut self.front { n.clip_to(other); }
        if let Some(n) = &mut self.back { n.clip_to(other); }
    }
    fn build(&mut self, polygons: Vec<Polygon>) {
        if polygons.is_empty() { return; }
        if self.plane.is_none() { self.plane = Some(polygons[0].plane); }
        let plane = self.plane.unwrap();
        let mut coplanar_front = Vec::new(); let mut coplanar_back = Vec::new();
        let mut front = Vec::new(); let mut back = Vec::new();
        for p in polygons { plane.split(p, &mut coplanar_front, &mut coplanar_back, &mut front, &mut back); }
        self.polygons.extend(coplanar_front);
        self.polygons.extend(coplanar_back);
        if !front.is_empty() { self.front.get_or_insert_with(|| Box::new(Node::new())).build(front); }
        if !back.is_empty() { self.back.get_or_insert_with(|| Box::new(Node::new())).build(back); }
    }
}

pub fn apply(
    a_vertices: &[Vec3], a_faces: &[Vec<usize>],
    b_vertices: &[Vec3], b_faces: &[Vec<usize>],
    operation: BooleanOperation,
) -> Option<(Vec<Vec3>, Vec<Vec<usize>>)> {
    let to_polygons = |vertices: &[Vec3], faces: &[Vec<usize>]| -> Vec<Polygon> {
        faces.iter().filter_map(|face| {
            let points: Vec<Vec3> = face.iter().filter_map(|&i| vertices.get(i).copied()).collect();
            Polygon::new(points)
        }).collect()
    };
    let mut a = Node::from_polygons(to_polygons(a_vertices, a_faces));
    let mut b = Node::from_polygons(to_polygons(b_vertices, b_faces));
    match operation {
        BooleanOperation::Union => {
            a.clip_to(&b); b.clip_to(&a); b.invert(); b.clip_to(&a); b.invert();
            a.build(b.all_polygons());
        }
        BooleanOperation::Difference => {
            a.invert(); a.clip_to(&b); b.clip_to(&a); b.invert(); b.clip_to(&a);
            b.invert(); a.build(b.all_polygons()); a.invert();
        }
        BooleanOperation::Intersect => {
            a.invert(); b.clip_to(&a); b.invert(); a.clip_to(&b); b.clip_to(&a);
            a.build(b.all_polygons()); a.invert();
        }
    }
    let polygons = a.all_polygons();
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    for polygon in polygons {
        if polygon.vertices.len() < 3 { continue; }
        let mut face = Vec::new();
        for point in polygon.vertices {
            let index = vertices.iter().position(|v: &Vec3| v.distance_squared(point) < 1.0e-8)
                .unwrap_or_else(|| { let i = vertices.len(); vertices.push(point); i });
            if face.last() != Some(&index) { face.push(index); }
        }
        if face.len() >= 3 && face.first() == face.last() { face.pop(); }
        if face.len() >= 3 { faces.push(face); }
    }
    if faces.is_empty() { None } else { Some((vertices, faces)) }
}
