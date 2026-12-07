//! Proven planar corner patches of multi-set chamfers. All sizes remain expressions.
use std::collections::BTreeMap;
use autodesk_core::{brep,geom::V3};
use serde_json::{json,Value};
use crate::edge_binding::{self,Geometry,Selection};

pub fn near(a:V3,b:V3)->bool {(0..3).all(|i|(a[i]-b[i]).abs()<1e-5)}
fn sub(a:V3,b:V3)->V3 {std::array::from_fn(|i|a[i]-b[i])}
fn norm(v:V3)->f64 {v.iter().map(|x|x*x).sum::<f64>().sqrt()}

#[derive(Debug,Clone,PartialEq)]
pub struct Plan {pub body:u64,pub at:V3,pub far:[V3;3],pub axes:[V3;3],pub sets:[usize;3],pub sizes:[f64;3]}

/// Candidates only. The caller must prove their triangle in the saved final body.
pub fn plans(groups:&[(f64,Vec<Selection>)])->Vec<Plan> {
    let mut at=BTreeMap::<(u64,[i64;3]),(V3,Vec<(usize,usize,V3,V3)>)>::new();
    for (set,(_,edges)) in groups.iter().enumerate() {for edge in edges {
        let Geometry::Line {a,b}=edge.geometry else{continue};
        for (p,q) in [(a,b),(b,a)] {
            let d=sub(q,p);let length=norm(d);if length<1e-5{continue;}
            let axis=std::array::from_fn::<_,3,_>(|i|d[i]/length);
            let Some(k)=(0..3).find(|&k|axis[k].abs()>1.-1e-9 && (0..3).all(|j|j==k || axis[j].abs()<1e-9))else{continue};
            at.entry((edge.body,p.map(|x|(x*1e5).round() as i64))).or_insert((p,vec![])).1.push((set,k,axis,q));
        }
    }}
    let mut out=Vec::new();
    for ((body,_),(p,edges)) in at {
        let mut by_axis:[Vec<_>;3]=std::array::from_fn(|_|vec![]);
        for e in edges {if !by_axis[e.1].iter().any(|old:&(usize,usize,V3,V3)|old.0==e.0 && near(old.3,e.3)){by_axis[e.1].push(e);}}
        if !by_axis.iter().all(|e|e.len()==1){continue;}
        let axes=std::array::from_fn(|i|by_axis[i][0].2);let sets=std::array::from_fn(|i|by_axis[i][0].0);
        if sets.iter().all(|s|*s==sets[0]){continue;}
        let sizes=sets.map(|s|groups[s].0);
        if sizes.iter().any(|&x|!x.is_finite() || x<=0.) || (0..3).any(|i|sizes[(i+1)%3]+sizes[(i+2)%3]<=sizes[i]+1e-7){continue;}
        out.push(Plan {body,at:p,far:std::array::from_fn(|i|by_axis[i][0].3),axes,sets,sizes});
    }
    out
}

impl Plan {
    pub fn triangle(&self)->[V3;3] {
        let [u,v,w]=self.axes;let [du,dv,dw]=self.sizes;
        [[(v,dw),(w,dv)],[(u,dw),(w,du)],[(u,dv),(v,du)]].map(|terms|
            std::array::from_fn(|i|self.at[i]+terms.iter().map(|(v,d)|v[i]*d).sum::<f64>()))
    }
    pub fn proved(&self,solid:&brep::Solid)->bool {
        if solid.points.is_empty(){return false;}
        // Preliminary exact-vertex bound; the native full-body bound is also checked.
        if (0..3).any(|i|{
            let bound=solid.points.iter().map(|p|p[i]).reduce(if self.axes[i][i]>0. {f64::min}else{f64::max}).unwrap();
            (self.at[i]-bound).abs()>1e-5
        }){return false;}
        let expected=self.triangle();
        solid.faces.iter().any(|face| {
            if !matches!(solid.surfaces.get(face.surface),Some(brep::Surface::Plane {..})) || face.loops.len()!=1{return false;}
            let brep::Loop::Edges(edges)=&face.loops[0]else{return false};if edges.len()!=3{return false;}
            let mut points=Vec::new();
            for &(edge,_) in edges {
                let Some(edge)=solid.edges.get(edge)else{return false};
                if !matches!(solid.curves.get(edge.curve),Some(brep::Curve::Line {..})){return false;}
                for i in [edge.start,edge.end] {let Some(&p)=solid.points.get(i)else{return false};if !points.iter().any(|&q|near(p,q)){points.push(p);}}
            }
            points.len()==3 && expected.iter().all(|&p|points.iter().any(|&q|near(p,q)))
        })
    }
}

#[derive(Debug,Clone,PartialEq)]
pub struct Anchor {pub body:u64,pub vertices:[V3;3],pub offsets:[String;2],pub values:[f64;2],pub edge_names:[Vec<String>;3],pub names_first:u64}

impl Anchor {
    pub fn bind(&mut self,edges:&[Value],bbox:&Value)->Result<(),String> {
        let min:V3=serde_json::from_value(bbox["min"].clone()).map_err(|_|"native corner bounds missing")?;
        let max:V3=serde_json::from_value(bbox["max"].clone()).map_err(|_|"native corner bounds missing")?;
        if (0..3).any(|i|(self.vertices[0][i]-min[i]).abs()>1e-5 && (self.vertices[0][i]-max[i]).abs()>1e-5){return Err("compound corner is not a native bounding corner".into());}
        for (i,p) in self.vertices.iter().enumerate() {
            let incident:Vec<_>=edges.iter().filter(|e|["start","end"].iter().any(|k|
                serde_json::from_value::<V3>(e[*k].clone()).is_ok_and(|q|near(*p,q)))).collect();
            if (i==0 && incident.len()!=3) || incident.len()<2{return Err("compound corner vertex has ambiguous native incidence".into());}
            if i==0 {for e in &incident {
                let a:V3=serde_json::from_value(e["start"].clone()).map_err(|_|"native corner endpoints missing")?;
                let b:V3=serde_json::from_value(e["end"].clone()).map_err(|_|"native corner endpoints missing")?;
                let mid:V3=serde_json::from_value(e["mid"].clone()).map_err(|_|"native corner midpoint missing")?;
                if !near(mid,std::array::from_fn(|k|(a[k]+b[k])/2.)) || (e["length"].as_f64().ok_or("native corner length missing")?-norm(sub(a,b))).abs()>1e-5{return Err("compound corner has a curved native edge".into());}
            }}
            self.edge_names[i]=incident.iter().map(|e|e["name"].as_str().filter(|n|!n.is_empty()).map(String::from).ok_or("native corner edge name missing")).collect::<Result<_,_>>()?;
        }
        Ok(())
    }
    pub fn sketch(&self,first:u64)->Value {
        let vertex=|i:usize|json!({"type":"vertex","at":self.vertices[i],"edges":self.edge_names[i].iter().map(|n|edge_binding::relocate(n,self.names_first,first)).collect::<Vec<_>>()});
        json!({"plane":{"type":"three_points","a":vertex(0),"b":vertex(1),"c":vertex(2)},
            "sketch":{"points":[{"id":"origin","pos":[0.,0.],"fixed":true},{"id":"p1","pos":self.values,"fixed":true,"exprs":{"x":self.offsets[0],"y":self.offsets[1]}}],"curves":[],"constraints":[]}})
    }
}

/// Later sets see exactly the line ends removed by earlier orthogonal sets.
pub fn trim(geometry:&Geometry,body:u64,corners:&[(u64,V3)],previous:&[(f64,Vec<Selection>)])->Geometry {
    let Geometry::Line {a,b}=*geometry else{return geometry.clone()};let direction=sub(b,a);let length=norm(direction);
    if length<1e-5{return geometry.clone();}let axis=direction.map(|x|x/length);let mut amounts=[0f64;2];
    for (i,p) in [a,b].iter().enumerate() {
        if !corners.iter().any(|&(id,q)|id==body && near(*p,q)){continue;}
        for (size,edges) in previous {for e in edges {
            if e.body!=body {continue;}let Geometry::Line {a:x,b:y}=e.geometry else{continue};
            let other=if near(*p,x){sub(y,x)}else if near(*p,y){sub(x,y)}else{continue};
            if norm(other)>1e-5 && (0..3).map(|k|axis[k]*other[k]/norm(other)).sum::<f64>().abs()<1e-8 {amounts[i]=amounts[i].max(*size);}
        }}
    }
    Geometry::Line {a:std::array::from_fn(|i|a[i]+axis[i]*amounts[0]),b:std::array::from_fn(|i|b[i]-axis[i]*amounts[1])}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn edge(a:V3,b:V3)->Selection {Selection {body:9,geometry:Geometry::Line {a,b}}}
    #[test]
    fn candidates_require_three_orthogonal_edges_distinct_sets_and_a_real_corner_plane() {
        let groups=vec![(0.2,vec![edge([0.;3],[0.,0.,9.])]),(0.2,vec![edge([0.;3],[5.4,0.,0.]),edge([0.;3],[0.,4.4,0.])])];
        let plans=plans(&groups);assert_eq!(plans.len(),1);
        assert_eq!(plans[0].triangle(),[[0.,0.2,0.2],[0.2,0.,0.2],[0.2,0.2,0.]]);
        let mut invalid=groups.clone();invalid[0].0=0.5;assert!(super::plans(&invalid).is_empty());
        invalid=groups.clone();invalid[1].1.pop();assert!(super::plans(&invalid).is_empty());
        invalid=vec![(0.2,groups.iter().flat_map(|g|g.1.clone()).collect())];assert!(super::plans(&invalid).is_empty());
        invalid=groups.clone();invalid[1].1.push(edge([0.;3],[-1.,0.,0.]));assert!(super::plans(&invalid).is_empty());
    }
    #[test]
    fn only_proven_corners_shorten_later_edges_by_earlier_perpendicular_sets() {
        let line=Geometry::Line {a:[0.;3],b:[5.4,0.,0.]};
        let previous=vec![(0.2,vec![edge([0.;3],[0.,0.,9.]),edge([5.4,0.,0.],[5.4,0.,9.])])];
        assert_eq!(trim(&line,9,&[(9,[0.;3]),(9,[5.4,0.,0.])],&previous),Geometry::Line {a:[0.2,0.,0.],b:[5.2,0.,0.]});
        assert_eq!(trim(&line,9,&[],&previous),line);
        assert_eq!(trim(&line,8,&[(9,[0.;3])],&previous),line);
    }
}
