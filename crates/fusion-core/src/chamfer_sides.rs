//! Bind independent setbacks to the source edge's oriented incident surfaces.
use autodesk_core::{brep::{FusionEdgeSide,Surface},geom::V3};
use serde_json::Value;

#[derive(Debug,Clone,PartialEq)]
pub struct TwoDistances {
    pub distance:String,
    pub tangent_chain:bool,
    /// Distance one support first; source flip is already applied.
    pub sides:Vec<[FusionEdgeSide;2]>,
    pub flip:bool,
}

fn dot(a:V3,b:V3)->f64 {(0..3).map(|i|a[i]*b[i]).sum()}
fn sub(a:V3,b:V3)->V3 {std::array::from_fn(|i|a[i]-b[i])}
fn unit(a:V3)->Option<V3> {let n=dot(a,a).sqrt();(n>1e-10 && n.is_finite()).then(||a.map(|v|v/n))}
fn point(v:&Value)->Option<V3> {let p:V3=serde_json::from_value(v.clone()).ok()?;p.iter().all(|x|x.is_finite()).then_some(p)}

fn matches(side:&FusionEdgeSide,face:&Value)->bool {
    match &side.surface {
        Surface::Plane {origin,normal,..}=>{
            let (Some(p),Some(n))=(point(&face["point"]),point(&face["plane_normal"]))else{return false};
            let expected=normal.map(|v|if side.forward {v}else{-v});
            face["surface_type"]=="plane" && face["exact"]==true && dot(sub(p,*origin),*normal).abs()<1e-5
                && (dot(n,expected)-1.).abs()<1e-8
        },
        Surface::Cone {centre,axis,radius,ratio,sine,..} if *ratio==1. && *sine==0.=>{
            let (Some(p),Some(a),Some(r))=(point(&face["cylinder"]["origin"]),point(&face["cylinder"]["axis"]),face["cylinder"]["radius"].as_f64())else{return false};
            let d=sub(p,*centre);let radial=sub(d,axis.map(|v|v*dot(d,*axis)));
            face["surface_type"]=="cylinder" && (dot(a,*axis).abs()-1.).abs()<1e-8
                && dot(radial,radial).sqrt()<1e-5 && (r-radius.abs()).abs()<1e-5
        },
        _=>false,
    }
}

fn normal_at(side:&FusionEdgeSide,p:V3)->Option<V3> {
    let n=match side.surface {
        Surface::Plane {normal,..}=>normal,
        Surface::Cone {centre,axis,ratio,sine,cosine,..} if ratio==1. && sine==0.=>{
            let d=sub(p,centre);unit(sub(d,axis.map(|v|v*dot(d,axis))))?.map(|v|v*cosine.signum())
        },
        _=>return None,
    };
    unit(n.map(|v|if side.forward {v}else{-v}))
}

/// Native two-sided chamfers choose the support whose outward normal at the
/// midpoint of the native analytic edge faces +Z most (or -Z with flip).
/// Equal or numerically indistinguishable leans cannot establish that ordering.
pub fn flip(pair:&[FusionEdgeSide;2],edge_name:&str,mid:V3,faces:&[Value])->Result<bool,String> {
    let adjacent=crate::face_binding::adjacent_faces(edge_name).ok_or("two-distance native edge adjacency is not read")?;
    let native:Vec<_>=adjacent.iter().map(|name| {
        let found:Vec<_>=faces.iter().filter(|f|f["name"].as_str()==Some(*name)).collect();
        match found.as_slice() {[f]=>Ok(*f),_=>Err("two-distance native edge has no unique incident faces")}
    }).collect::<Result<_,_>>()?;
    let direct=matches(&pair[0],native[0]) && matches(&pair[1],native[1]);
    let reverse=matches(&pair[0],native[1]) && matches(&pair[1],native[0]);
    if direct==reverse {return Err("two-distance source supports do not uniquely match both native incident surfaces".into());}
    let a=normal_at(&pair[0],mid).ok_or("two-distance first support normal is not analytic")?;
    let b=normal_at(&pair[1],mid).ok_or("two-distance second support normal is not analytic")?;
    if (a[2]-b[2]).abs()<=1e-9 {return Err("two-distance supports face Z equally; native chamfer cannot choose the source first side reliably".into());}
    Ok(a[2]<b[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn plane(normal:V3)->FusionEdgeSide {FusionEdgeSide {surface:Surface::Plane {origin:[0.;3],normal,u:[1.,0.,0.]},forward:true,coedge_reversed:false}}
    #[test]
    fn first_support_survives_swapped_names_and_equal_current_distances() {
        let pair=[plane([0.,0.,1.]),plane([0.,-1.,0.])];
        let faces=vec![json!({"name":"top","surface_type":"plane","exact":true,"point":[1,1,0],"plane_normal":[0,0,1]}),
            json!({"name":"front","surface_type":"plane","exact":true,"point":[1,0,-1],"plane_normal":[0,-1,0]})];
        assert!(!flip(&pair,"front|top",[1.,0.,0.],&faces).unwrap());
        assert!(flip(&[pair[1].clone(),pair[0].clone()],"top|front",[1.,0.,0.],&faces).unwrap());
        let mut wrong=faces.clone();wrong[0]["plane_normal"]=json!([0,0,-1]);assert!(flip(&pair,"front|top",[1.,0.,0.],&wrong).is_err());
    }
    #[test]
    fn ties_are_refused_instead_of_being_guessed_from_face_order() {
        let pair=[plane([1.,0.,0.]),plane([0.,-1.,0.])];
        let faces=vec![json!({"name":"right","surface_type":"plane","exact":true,"point":[0,1,1],"plane_normal":[1,0,0]}),
            json!({"name":"front","surface_type":"plane","exact":true,"point":[1,0,1],"plane_normal":[0,-1,0]})];
        assert!(flip(&pair,"right|front",[0.,0.,1.],&faces).unwrap_err().contains("equally"));
    }
}
