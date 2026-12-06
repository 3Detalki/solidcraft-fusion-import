//! Match the whole source analytic edge to native edge intervals, including seams.
use autodesk_core::geom::V3;
use serde_json::Value;
use std::f64::consts::TAU;

#[derive(Debug,Clone,PartialEq)]
pub enum Geometry {
    Line {a:V3,b:V3},
    Circle {center:V3,normal:V3,x:V3,radius:f64,from:f64,sweep:f64},
}

#[derive(Debug,Clone,PartialEq)]
pub struct Selection {pub body:u64,pub geometry:Geometry}

fn dot(a:V3,b:V3)->f64 {(0..3).map(|i|a[i]*b[i]).sum()}
fn sub(a:V3,b:V3)->V3 {std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:V3,b:V3)->V3 {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn point(v:&Value)->Option<V3> {let a:[f64;3]=serde_json::from_value(v.clone()).ok()?;a.iter().all(|x|x.is_finite()).then_some(a)}
const EPS:f64=1e-5;

impl Geometry {
    pub fn of_curve(curve:&autodesk_core::brep::Curve,start:V3,end:V3,middle:V3)->Option<Self> {
        use autodesk_core::brep::Curve;
        match curve {
            Curve::Line {..} => Some(Self::Line {a:start,b:end}),
            Curve::Ellipse {centre,normal,major,radius,ratio} if (*ratio-1.).abs()<1e-9 => {
                let y=cross(*normal,*major);
                let angle=|p| {let v=sub(p,*centre);dot(v,y).atan2(dot(v,*major))};
                let from=angle(start);let mut sweep=(angle(end)-from).rem_euclid(TAU);
                if dot(sub(start,end),sub(start,end)).sqrt()<EPS {sweep=TAU;}
                else if (angle(middle)-from).rem_euclid(TAU)>sweep+EPS/radius {sweep-=TAU;}
                Some(Self::Circle {center:*centre,normal:*normal,x:*major,radius:*radius,from,sweep})
            },
            _=>None,
        }
    }

    fn length(&self)->f64 {match self {Self::Line {a,b}=>dot(sub(*b,*a),sub(*b,*a)).sqrt(),
        Self::Circle {radius,sweep,..}=>radius*sweep.abs()}}

    fn position(&self,p:V3)->Option<f64> {
        match *self {
            Self::Line {a,b}=>{
                let d=sub(b,a);let length=dot(d,d).sqrt();if length<EPS {return None;}
                let t=dot(sub(p,a),d)/length;
                let projected=std::array::from_fn(|i|a[i]+t*d[i]/length);
                (dot(sub(p,projected),sub(p,projected)).sqrt()<EPS && t>=-EPS && t<=length+EPS).then_some(t.clamp(0.,length))
            },
            Self::Circle {center,normal,x,radius,from,sweep}=>{
                let d=sub(p,center);
                if dot(d,normal).abs()>EPS || (dot(d,d).sqrt()-radius).abs()>EPS {return None;}
                let angle=dot(d,cross(normal,x)).atan2(dot(d,x));
                let mut t=((angle-from)*sweep.signum()).rem_euclid(TAU)*radius;
                if TAU*radius-t<EPS {t=0.;}
                let length=radius*sweep.abs();
                (t<=length+EPS).then_some(t.clamp(0.,length))
            },
        }
    }

    fn intervals(&self,e:&Value)->Option<Vec<(f64,f64)>> {
        let (a,b,m)=(point(&e["start"])?,point(&e["end"])?,point(&e["mid"])?);
        let (a,b,m)=(self.position(a)?,self.position(b)?,self.position(m)?);
        let length=e["length"].as_f64()?;
        if !length.is_finite() || length<EPS {return None;}
        let total=self.length();
        let closed=matches!(self,Self::Circle {sweep,..} if (sweep.abs()-TAU).abs()<1e-9);
        if !closed {
            let (lo,hi)=(a.min(b),a.max(b));
            return ((hi-lo-length).abs()<EPS && m>=lo-EPS && m<=hi+EPS).then_some(vec![(lo,hi)]);
        }
        if (length-total).abs()<EPS && (a-b).abs()<EPS {return Some(vec![(0.,total)]);}
        for (start,end) in [(a,b),(b,a)] {
            let end=if end<=start {end+total}else{end};
            let mid=if m<start {m+total}else{m};
            if (end-start-length).abs()>EPS || mid<start-EPS || mid>end+EPS {continue;}
            return Some(if end>total {vec![(start,total),(0.,end-total)]}else{vec![(start,end)]});
        }
        None
    }

    /// The native edges must partition the entire source edge exactly once.
    pub fn bind(&self,edges:&[Value])->Result<Vec<(V3,String)>,String> {
        let mut intervals=Vec::new();let mut selected=Vec::new();
        for e in edges {
            let Some(parts)=self.intervals(e) else{continue};
            let name=e["name"].as_str().filter(|s|!s.is_empty()).ok_or("matched edge has no persistent name")?;
            if selected.iter().any(|(_,n)|n==name) {return Err("matched native edge names are ambiguous".into());}
            selected.push((point(&e["mid"]).ok_or("matched edge has no interior pick")?,name.to_string()));
            intervals.extend(parts);
        }
        intervals.sort_by(|a,b|a.0.total_cmp(&b.0));let mut end=0.;
        for (a,b) in intervals {
            if (a-end).abs()>EPS || b<a+EPS {return Err("native edges overlap or leave a gap in the source edge".into());}
            end=b;
        }
        if selected.is_empty() || (end-self.length()).abs()>EPS {return Err("native edges do not cover the source edge".into());}
        Ok(selected)
    }
}

/// Native persistent names contain feature-id atoms, not display feature names.
pub fn relocate(name:&str,old:u64,new:u64)->String {
    let bytes=name.as_bytes();let mut out=String::new();let mut p=0;
    while p<bytes.len() {
        if bytes[p]==b'F' && bytes.get(p+1).is_some_and(u8::is_ascii_digit) {
            let start=p+1;let mut end=start;while bytes.get(end).is_some_and(u8::is_ascii_digit){end+=1;}
            if matches!(bytes.get(end),Some(b':'|b'.')) {
                if let Ok(id)=name[start..end].parse::<u64>() {
                    if let Some(id)=id.checked_sub(old).and_then(|v|v.checked_add(new)) {
                        out.push('F');out.push_str(&id.to_string());p=end;continue;
                    }
                }
            }
        }
        let ch=name[p..].chars().next().unwrap();out.push(ch);p+=ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;use serde_json::json;
    #[test]
    fn a_source_arc_split_at_the_native_seam_binds_both_arcs_and_not_the_seam_edge() {
        let g=Geometry::Circle {center:[0.;3],normal:[0.,0.,1.],x:[1.,0.,0.],radius:5.,from:-TAU/6.,sweep:TAU/3.};
        let p=|a:f64|[5.*a.cos(),5.*a.sin(),0.];
        let edge=|a:f64,b:f64,n:&str|json!({"start":p(a),"end":p(b),"mid":p((a+b)/2.),"length":5.*(b-a).abs(),"name":n});
        let es=vec![edge(-TAU/6.,0.,"F10:side:a|F20:bottom#1"),edge(0.,TAU/6.,"F10:side:a|F20:bottom#2"),
            json!({"start":[5.,0.,0.],"end":[5.,0.,-2.],"mid":[5.,0.,-1.],"length":2.,"name":"seam"})];
        let bound=g.bind(&es).unwrap();assert_eq!(bound.len(),2);assert!(bound.iter().all(|(_,n)|n!="seam"));
        assert!(g.bind(&es[..1]).is_err());
        let mut duplicate=es.clone();duplicate.push(edge(-TAU/6.,0.,"duplicate"));assert!(g.bind(&duplicate).is_err());
        assert_eq!(relocate(&bound[0].1,10,100),"F100:side:a|F110:bottom#1");
        assert_eq!(relocate("F11:top@F20.4|F12:side:a",10,100),"F101:top@F110.4|F102:side:a");
    }
    #[test]
    fn a_closed_circle_can_be_partitioned_across_the_source_parameter_seam() {
        let g=Geometry::Circle {center:[0.;3],normal:[0.,0.,1.],x:[1.,0.,0.],radius:2.,from:0.3,sweep:TAU};
        let p=|a:f64|[2.*a.cos(),2.*a.sin(),0.];
        let es:Vec<_>=(0..4).map(|i|{let a=i as f64*TAU/4.;let b=a+TAU/4.;
            json!({"start":p(a),"end":p(b),"mid":p((a+b)/2.),"length":TAU/2.,"name":format!("F1:side:{i}")})}).collect();
        assert_eq!(g.bind(&es).unwrap().len(),4);
        assert!(g.bind(&es[1..]).is_err());
    }
}
