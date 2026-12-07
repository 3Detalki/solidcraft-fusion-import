//! Exact planar input face and its associative native face-profile binding.
use std::collections::BTreeSet;
use autodesk_core::{brep,geom::V3};
use serde_json::Value;
use crate::edge_binding::Geometry;

#[derive(Debug,Clone,PartialEq)]
pub struct Selection {pub body:u64,pub plane:[V3;3],pub boundary:Vec<Geometry>}
fn dot(a:V3,b:V3)->f64 {(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:V3,b:V3)->V3 {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn point(v:&Value)->Option<V3>{let a:V3=serde_json::from_value(v.clone()).ok()?;a.iter().all(|x|x.is_finite()).then_some(a)}

impl Selection {
    /// To Object ends at the supporting plane; a later cut can change its trim.
    pub fn bind_plane(&self,faces:&[Value])->Result<(String,V3),String> {
        let normal=cross(self.plane[1],self.plane[2]);
        let found:Vec<_>=faces.iter().filter_map(|face| {
            let (p,n,name)=(point(&face["point"])?,point(&face["plane_normal"])?,face["name"].as_str()?);
            (face["surface_type"]=="plane" && face["exact"]==true && (dot(n,normal)-1.).abs()<1e-8
                && dot(std::array::from_fn(|i|p[i]-self.plane[0][i]),normal).abs()<1e-5).then(||(name.to_string(),p))
        }).collect();
        match found.as_slice(){[one]=>Ok(one.clone()),_=>Err("target plane has no unique oriented native face in its source body".into())}
    }
    pub fn of_face(body:u64,solid:&brep::Solid)->Option<Self> {
        let [face]=solid.faces.as_slice()else{return None};
        let brep::Surface::Plane {origin,normal,u}=solid.surfaces.get(face.surface)?else{return None};
        let n=normal.map(|v|if face.forward {v}else{-v});
        if (dot(n,n)-1.).abs()>1e-9 || (dot(*u,*u)-1.).abs()>1e-9 || dot(n,*u).abs()>1e-9{return None;}
        let mut uses=std::collections::BTreeMap::<usize,usize>::new();
        for loop_ in &face.loops {
            let brep::Loop::Edges(edges)=loop_ else{return None};
            for &(edge,_) in edges {*uses.entry(edge).or_default()+=1;}
        }
        let mut boundary=Vec::new();
        for (index,count) in uses {
            if count==2 {continue;}
            if count!=1{return None;}
            let edge=solid.edges.get(index)?;
            boundary.push(Geometry::of_curve(solid.curves.get(edge.curve)?,*solid.points.get(edge.start)?,
                *solid.points.get(edge.end)?,solid.inner.get(index)?[1])?);
        }
        (!boundary.is_empty()).then_some(Self {body,plane:[*origin,*u,cross(n,*u)],boundary})
    }

    pub fn bind(&self,edges:&[Value],faces:&[Value])->Result<(String,V3),String> {
        let mut boundary=BTreeSet::new();
        for curve in &self.boundary {
            for (_,name) in curve.bind(edges)? {boundary.insert(name);}
        }
        let normal=cross(self.plane[1],self.plane[2]);let mut found=Vec::new();
        for face in faces {
            let (Some(p),Some(n),Some(name))=(point(&face["point"]),point(&face["plane_normal"]),face["name"].as_str())else{continue};
            if face["surface_type"]!="plane" || face["exact"]!=true || (dot(n,normal)-1.).abs()>1e-8
                || dot(std::array::from_fn(|i|p[i]-self.plane[0][i]),normal).abs()>1e-5 {continue;}
            let mut native=BTreeSet::new();
            for edge in edges {
                let Some(edge_name)=edge["name"].as_str()else{continue};
                let Some(adjacent)=adjacent_faces(edge_name)else{
                    // Closed periodic faces have a seam named by their one incident face.
                    if faces.iter().any(|face|face["name"].as_str()==Some(edge_root(edge_name))){continue;}
                    return Err("native face adjacency names are not read".into());
                };
                if adjacent.iter().filter(|&&f|f==name).count()==1 {native.insert(edge_name.to_string());}
            }
            if native==boundary {found.push((name.to_string(),p));}
        }
        match found.as_slice() {[one]=>Ok(one.clone()),_=>Err("source face has no unique native face with the same complete boundary".into())}
    }
}

fn edge_root(name:&str)->&str {
    match name.rsplit_once('~') {Some((root,n)) if !n.is_empty() && n.bytes().all(|c|c.is_ascii_digit())=>root,_=>name}
}

pub(crate) fn adjacent_faces(name:&str)->Option<[&str;2]> {
    let name=edge_root(name);
    let (mut round,mut square,mut split)=(0i32,0i32,None);
    for (i,ch) in name.char_indices() {
        match ch {'('=>round+=1,')'=>round-=1,'['=>square+=1,']'=>square-=1,
            '|' if round==0 && square==0=>{if split.replace(i).is_some(){return None;}},_=>{}}
        if round<0 || square<0{return None;}
    }
    let split=split?;(round==0 && square==0).then_some([&name[..split],&name[split+1..]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rectangle()->(Selection,Vec<Value>,Value) {
        let points=[[0.,0.,2.],[10.,0.,2.],[10.,8.,2.],[0.,8.,2.]];
        let boundary:Vec<_>=(0..4).map(|i|Geometry::Line {a:points[i],b:points[(i+1)%4]}).collect();
        let edges=boundary.iter().enumerate().map(|(i,g)|{
            let Geometry::Line {a,b}=g else{unreachable!()};
            json!({"name":format!("F10:top|F10:side:l{i}"),"start":a,"end":b,
                "mid":std::array::from_fn::<_,3,_>(|k|(a[k]+b[k])/2.),
                "length":dot(std::array::from_fn(|k|a[k]-b[k]),std::array::from_fn(|k|a[k]-b[k])).sqrt()})
        }).collect();
        (Selection {body:90,plane:[[0.,0.,2.],[1.,0.,0.],[0.,1.,0.]],boundary},edges,
            json!({"name":"F10:top","point":[5.,4.,2.],"plane_normal":[0.,0.,1.],"surface_type":"plane","exact":true}))
    }

    #[test]
    fn face_binding_requires_the_complete_unique_oriented_planar_boundary() {
        let (selection,mut edges,face)=rectangle();
        assert!(selection.bind_plane(&[face.clone()]).is_ok());
        assert!(selection.bind_plane(&[face.clone(),face.clone()]).is_err());
        assert_eq!(selection.bind(&edges,&[face.clone()]).unwrap(),("F10:top".into(),[5.,4.,2.]));
        assert!(selection.bind(&edges[..3],&[face.clone()]).is_err());
        assert!(selection.bind(&edges,&[face.clone(),face.clone()]).is_err());
        let mut wrong=face.clone();wrong["plane_normal"]=json!([0.,0.,-1.]);
        assert!(selection.bind_plane(&[wrong.clone()]).is_err());
        assert!(selection.bind(&edges,&[wrong]).is_err());
        let mut wrong=face.clone();wrong["point"]=json!([5.,4.,2.01]);
        assert!(selection.bind(&edges,&[wrong]).is_err());
        // A hole is another boundary, even when the outer perimeter matches.
        edges.push(json!({"name":"F10:top|F20:hole","start":[4.,3.,2.],"end":[6.,3.,2.],"mid":[5.,3.,2.],"length":2.}));
        assert!(selection.bind_plane(&[face.clone()]).is_ok());
        assert!(selection.bind(&edges,&[face]).is_err());
    }

    #[test]
    fn adjacency_reads_nested_blends_and_excludes_periodic_seams() {
        assert_eq!(adjacent_faces("blend(F1:top|F2:side)[x|y]@F20.1|F10:top"),
            Some(["blend(F1:top|F2:side)[x|y]@F20.1","F10:top"]));
        assert!(adjacent_faces("F1:a|F2:b|F3:c").is_none());
        assert_eq!(adjacent_faces("F1:bottom|F10:top#2~1"),Some(["F1:bottom","F10:top#2"]));
        assert!(adjacent_faces("blend(F1:a|F2:b|F3:c").is_none());
        let (selection,mut edges,face)=rectangle();
        edges.push(json!({"name":"F10:top|F10:top","start":[3.,3.,2.],"end":[4.,3.,2.],"mid":[3.5,3.,2.],"length":1.}));
        edges.push(json!({"name":"F10:top~1","start":[3.,3.,2.],"end":[4.,3.,2.],"mid":[3.5,3.,2.],"length":1.}));
        assert!(selection.bind(&edges,&[face.clone()]).is_ok());
        edges.push(json!({"name":"unread","start":[3.,3.,2.],"end":[4.,3.,2.],"mid":[3.5,3.,2.],"length":1.}));
        assert!(selection.bind(&edges,&[face]).is_err());
    }
}
