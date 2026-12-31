use omnifile::{
    api::{GeometryDocument, GeometryPart, Mesh, Vertex},
    desktop::json::document::{self, Value},
    mesh::glb,
};
use std::{alloc::System, fs, path::Path};
type Point = [f64; 2];
fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn contour(data: &str) -> Vec<Point> {
    let mut tokens = data.split_whitespace();
    let mut points = vec![];
    while let Some(cmd) = tokens.next() {
        let mut point = || {
            [
                tokens.next().unwrap().parse::<f64>().unwrap(),
                tokens.next().unwrap().parse::<f64>().unwrap(),
            ]
        };
        match cmd {
            "L" => points.push(point()),
            "C" => {
                let a = *points.last().unwrap();
                let b = point();
                let c = point();
                let d = point();
                for i in 1..=24 {
                    let t = i as f64 / 24.;
                    let s = 1. - t;
                    points.push([0, 1].map(|j| {
                        s * s * s * a[j]
                            + 3. * s * s * t * b[j]
                            + 3. * s * t * t * c[j]
                            + t * t * t * d[j]
                    }));
                }
            }
            _ => panic!("invalid path {cmd}"),
        }
    }
    if points.first() == points.last() {
        points.pop();
    }
    points
}
fn add(mesh: &mut Mesh<System>, colors: &mut Vec<[f32; 3]>, mut p: Vec<Point>, rgb: [f32; 3], depth: f64) {
    let start = mesh.vertices.len() as u32;
    let n = p.len() as u32;
    let area: f64 = (0..p.len())
        .map(|i| cross([0., 0.], p[i], p[(i + 1) % p.len()]))
        .sum();
    if area < 0. {
        p.reverse();
    }
    for z in [depth, -depth] {
        for &v in &p {
            mesh.vertices.try_push(Vertex {
                position: [v[0], v[1], z],
                ..Default::default()
            }).unwrap();
            colors.push(rgb);
        }
    }
    let mut ring: Vec<usize> = (0..p.len()).collect();
    while ring.len() > 2 {
        let len = ring.len();
        let i = (0..len)
            .find(|i| {
                let a = ring[(i + len - 1) % len];
                let b = ring[*i];
                let c = ring[(i + 1) % len];
                cross(p[a], p[b], p[c]) > 1e-12
                    && ring.iter().all(|&j| {
                        [a, b, c].contains(&j)
                            || cross(p[a], p[b], p[j]) < -1e-12
                            || cross(p[b], p[c], p[j]) < -1e-12
                            || cross(p[c], p[a], p[j]) < -1e-12
                    })
            })
            .expect("invalid contour");
        let a = start + ring[(i + len - 1) % len] as u32;
        let b = start + ring[i] as u32;
        let c = start + ring[(i + 1) % len] as u32;
        mesh.indices.try_extend_from_slice(&[a, b, c, a + n, c + n, b + n]).unwrap();
        ring.remove(i);
    }
    for i in 0..n {
        let a = start + i;
        let b = start + (i + 1) % n;
        mesh.indices.try_extend_from_slice(&[a, a + n, b, b, a + n, b + n]).unwrap();
    }
}
fn linear(color: &str) -> [f32; 3] {
    let n = u32::from_str_radix(color.strip_prefix('#').unwrap(), 16).unwrap();
    [16, 8, 0].map(|shift| {
        let v = ((n >> shift) & 255u32) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}
fn export(path: &Path, mesh: Mesh<System>, colors: Vec<[f32; 3]>) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in &mesh.vertices {
        for j in 0..3 {
            lo[j] = lo[j].min(v.position[j] as f32);
            hi[j] = hi[j].max(v.position[j] as f32);
        }
    }
    let count = mesh.vertices.len();
    let mut doc = GeometryDocument::new(System);
    let mut part = GeometryPart::new(System);
    part.mesh = Some(mesh);
    doc.parts.try_push(part).unwrap();
    let raw = glb::write_geometry(&doc, System).unwrap();
    let (json, binary) = glb::read_chunks(&raw).unwrap();
    let mut bin = binary.to_vec();
    for rgb in colors {
        for value in rgb {
            bin.extend(value.to_le_bytes());
        }
    }
    let parsed: Value<System> = document::from_slice(json, System).unwrap();
    let mut root = Value::Null;
    for (key, value) in parsed.as_object().unwrap().iter() {
        root.try_insert(key.as_str(), value.try_clone(System).unwrap(), System).unwrap();
    }
    let parse = |s: &str| document::from_str::<Value<System>, _>(s, System).unwrap();
    let acc = root.get_mut("accessors").unwrap().as_array_mut().unwrap();
    let mut position = Value::Null;
    for (key, value) in acc[0].as_object().unwrap().iter() {
        position.try_insert(key.as_str(), value.try_clone(System).unwrap(), System).unwrap();
    }
    position.try_insert("min", parse(&format!("{lo:?}")), System).unwrap();
    position.try_insert("max", parse(&format!("{hi:?}")), System).unwrap();
    acc[0] = position;
    acc.try_push(parse(&format!(
        r#"{{"bufferView":2,"componentType":5126,"count":{count},"type":"VEC3"}}"#
    ))).unwrap();
    root.get_mut("bufferViews")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .try_push(parse(&format!(
            r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
            binary.len(),
            count * 12
        ))).unwrap();
    root.try_insert(
        "buffers",
        parse(&format!(r#"[{{"byteLength":{}}}]"#, bin.len())),
        System,
    ).unwrap();
    root.try_insert("meshes",parse(r#"[{"primitives":[{"attributes":{"POSITION":0,"COLOR_0":2},"indices":1,"material":0}]}]"#), System).unwrap();
    root.try_insert("materials",parse(r#"[{"name":"Clivaris","pbrMetallicRoughness":{"metallicFactor":0.12,"roughnessFactor":0.48}}]"#), System).unwrap();
    let json = document::to_vec(&root, System).unwrap();
    let result = glb::write_chunks(&json, &bin, System).unwrap();
    let check = glb::read_geometry(&result, System).unwrap();
    assert_eq!(check.parts[0].mesh.as_ref().unwrap().vertices.len(), count);
    fs::write(path, result.as_slice()).unwrap();
}
fn ribbon(dir: &Path, output: &Path) {
    let palette: Value<System> = document::from_slice(&fs::read(dir.join("psyche.json")).unwrap(), System).unwrap();
    let folds = palette.get("folds").unwrap().as_array().unwrap();
    let mut mesh = Mesh::new(System);
    let mut colors = vec![];
    let panels = [
        [[278., 341.], [489., 459.], [489., 592.], [278., 721.]],
        [[724., 328.], [873., 418.], [972., 359.], [972., 190.]],
        [[278., 341.], [489., 459.], [972., 190.], [750., 61.]],
        [[278., 721.], [489., 592.], [655., 690.], [427., 813.]],
        [[427., 813.], [591., 914.], [982., 692.], [823., 593.]],
    ];
    for (index, [a, b, c, d]) in panels.into_iter().enumerate() {
        let stops = folds[index].as_array().unwrap();
        let depth = [0.060, 0.060, 0.075, 0.075, 0.09][index];
        let first = mesh.vertices.len() as u32;
        let steps = (stops.len() - 1) * 12;
        let flip = cross(a, b, c) > 0.;
        let mut face = |[a, b, c, d]: [u32; 4]| {
            mesh.indices.try_extend_from_slice(&if flip {
                [a, c, b, a, d, c]
            } else {
                [a, b, c, a, c, d]
            }).unwrap();
        };
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let k = (i / 12).min(stops.len() - 2);
            let u = (i - k * 12) as f32 / 12.;
            let left = linear(stops[k].as_str().unwrap());
            let right = linear(stops[k + 1].as_str().unwrap());
            let rgb = [0, 1, 2].map(|j| left[j] * (1. - u) + right[j] * u);
            for (p, q, z) in [(a, d, depth), (b, c, depth), (b, c, -depth), (a, d, -depth)] {
                let x = p[0] * (1. - t) + q[0] * t;
                let y = p[1] * (1. - t) + q[1] * t;
                mesh.vertices.try_push(Vertex {
                    position: [(x - 630.) / 426.5, (487.5 - y) / 426.5, z],
                    ..Default::default()
                }).unwrap();
                colors.push(rgb);
            }
            let n = first + i as u32 * 4;
            if i == 0 {
                face([n, n + 3, n + 2, n + 1]);
            }
            if i == steps {
                face([n, n + 1, n + 2, n + 3]);
            }
            if i > 0 {
                for j in 0..4 {
                    let next = (j + 1) % 4;
                    face([n - 4 + j, n - 4 + next, n + next, n + j]);
                }
            }
        }
    }
    export(&output.join("Clivaris-Psyche.glb"), mesh, colors);
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand");
    let output = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| dir.clone());
    fs::create_dir_all(&output).unwrap();
    ribbon(&dir, &output);
    let theme: Value<System> = document::from_slice(&fs::read(dir.join("copper.json")).unwrap(), System).unwrap();
    let source = fs::read_to_string(dir.join("symbols.txt")).unwrap();
    for group in source.trim().split("\n\n") {
        let mut lines = group.lines();
        let name = lines.next().unwrap();
        println!("{name}");
        let shapes: Vec<_> = lines
            .map(|line| {
                let (color, shape) = line.split_once(' ').unwrap();
                (color, contour(shape))
            })
            .collect();
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for (_, p) in &shapes {
            for v in p {
                for j in 0..2 {
                    lo[j] = lo[j].min(v[j]);
                    hi[j] = hi[j].max(v[j]);
                }
            }
        }
        let scale = 2. / (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let mut mesh = Mesh::new(System);
        let mut colors = vec![];
        for (color, mut p) in shapes {
            for v in &mut p {
                v[0] = (v[0] - (hi[0] + lo[0]) / 2.) * scale;
                v[1] = ((hi[1] + lo[1]) / 2. - v[1]) * scale;
            }
            let rgb = linear(theme.get(color).unwrap().as_str().unwrap());
            add(
                &mut mesh,
                &mut colors,
                p,
                rgb,
                if color == "ink" { 0.06 } else { 0.085 },
            );
        }
        export(&output.join(format!("{name}.glb")), mesh, colors);
    }
}
