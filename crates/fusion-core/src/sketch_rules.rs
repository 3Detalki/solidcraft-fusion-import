//! Source-owned sketch graphs; no coordinate-based merging or invented constraints.
use super::*;
const POINT:&str="C2CEDAE7";
const CONSTRAINT:&str="60403D47";

fn local(design:&Design<'_>,c:&mut Cursor<'_>)->Option<u64> {
    match design.reference(c)? {Ref::Here(id)=>Some(id),_=>None}
}

fn lists(design:&Design<'_>,sketch:u64)->Option<(Vec<u64>,Vec<u64>)> {
    if design.version!=8 || design.class_version(sketch)!=18{return None;}
    let d=design.bytes(sketch);let mut c=Cursor {d,p:fields(d)?};c.s16()?;c.take(8)?;
    let mut list=||->Option<Vec<u64>> {
        if c.u8()?!=1{return None;}let n=c.count(11)?;(0..n).map(|_|local(design,&mut c)).collect()
    };
    Some((list()?,list()?))
}

fn point(design:&Design<'_>,id:u64,sketch:u64)->Option<(V2,bool,bool)> {
    if design.group(id)!=POINT || design.class_version(id)!=11 || design.owner(id)!=Some(sketch){return None;}
    let d=design.bytes(id);let mut c=Cursor {d,p:fields(d)?};
    if design.group(local(design,&mut c)?)!="362B7EC3" {return None;}
    let flags=c.take(8)?;let origin=flags==[0,0,0,1,1,1,0,0];
    if !origin && (flags[..6]!=[0,0,0,0,1,0] || flags[6]>1 || flags[7]!=0){return None;}
    let xyz=f64s::<3>(&mut c)?;if xyz[2].abs()>FLAT || (origin && xyz.iter().any(|v|v.abs()>FLAT)){return None;}
    Some(([xyz[0]*MM,xyz[1]*MM],origin || flags[6]==1,origin))
}

fn operands(design:&Design<'_>,id:u64,sketch:u64)->Option<(u64,Vec<u64>)> {
    if design.group(id)!=CONSTRAINT || design.class_version(id)!=3{return None;}
    let d=design.bytes(id);let (_,p)=structure::header(d,id)?;let mut c=Cursor {d,p};
    if c.u8()?!=1{return None;}let n=c.count(15)?;let mut first=Vec::new();
    for _ in 0..n {first.push(local(design,&mut c)?);if c.u32()?>3{return None;}}
    if c.u8()?!=1{return None;}let n=c.count(16)?;
    for _ in 0..n {c.s8()?;if c.s8()?!=std::str::from_utf8(ATTRIBUTE).ok()?{return None;}c.u64()?;}
    if local(design,&mut c)?!=sketch{return None;}let kind=c.u64()?;let n=c.count(11)?;
    let entities=(0..n).map(|_|local(design,&mut c)).collect::<Option<Vec<_>>>()?;
    if c.u8()?!=0 || c.p!=d.len(){return None;}
    let mut a=first;let mut b=entities.clone();a.sort_unstable();b.sort_unstable();
    (a==b && entities.iter().all(|&i|design.owner(i)==Some(sketch))).then_some((kind,entities))
}

fn dimension<'a>(design:&Design<'_>,id:u64,sketch:u64,feature:u64,all:&'a [Parameter])->Option<(u64,Vec<u64>,&'a Parameter)> {
    match (design.group(id),design.class_version(id)) {("664AD49F",0)|("8C780195",3)=>{},_=>return None}
    let d=design.bytes(id);let refs=structure::references_at(d,&design.ids,design.version);
    let slots:Vec<_>=refs.into_iter().filter(|&(i,_)|design.group(i)==ITEM).collect();let [(item,p)]=slots.as_slice()else{return None;};
    let params:Vec<_>=all.iter().filter(|p|p.item==Some(*item)).collect();let [parameter]=params.as_slice()else{return None;};let parameter=*parameter;
    if design.refs_of(*item,SKETCH_FEATURE)!=[feature] || !LENGTHS.contains(&parameter.unit.as_str()) || parameter.value<=0. {return None;}
    let mode=Cursor {d,p:p.checked_sub(8)?}.u64()?;
    let mut c=Cursor {d,p:*p};if local(design,&mut c)?!=*item{return None;}let n=c.count(11)?;
    let entities=(0..n).map(|_|local(design,&mut c)).collect::<Option<Vec<_>>>()?;
    if c.u8()?!=0{return None;}let (_,len)=structure::header(d.get(c.p..)?,id)?;c.p+=len;
    if local(design,&mut c)?!=sketch || design.owner(id)!=Some(sketch) || entities.iter().any(|&e|design.owner(e)!=Some(sketch)){return None;}
    let expected=if design.group(id)=="664AD49F" {"Diameter Dimension"}else{"Linear Dimension"};
    parameter.role.starts_with(expected).then_some((mode,entities,parameter))
}

fn offset_rule(p:usize,l:usize,points:&[Value],curves:&[Curve],value:f64)->Result<Value,String> {
    let Piece::Line(a,b)=curves[l].piece else{return Err("offset line missing".into());};
    let point:V2=serde_json::from_value(points[p]["pos"].clone()).map_err(|_|"offset point missing")?;
    let (dx,dy)=(b[0]-a[0],b[1]-a[1]);let length=dx.hypot(dy);
    if length<=1e-9 {return Err("offset line is degenerate".into());}
    let measured=(dx*(point[1]-a[1])-dy*(point[0]-a[0])).abs()/length;
    if (measured-value).abs()>1e-6{return Err("offset disagrees with saved point and line".into());}
    Ok(json!({"type":"point_line_distance","p":p,"l":l,"value":value}))
}

/// Orientation parity in the decoded graph: parallel = 0, perpendicular = 1.
/// Saved geometric parallelism without such a relation is deliberately insufficient.
fn parallel(a:usize,b:usize,rules:&[Value],written:&[Value],points:&[Value],curves:&[Curve])->bool {
    let n=written.len();let mut edges=vec![Vec::new();n+2];
    let mut relate=|a:usize,b:usize,perpendicular:bool| {
        if a<n+2 && b<n+2 {edges[a].push((b,perpendicular));edges[b].push((a,perpendicular));}
    };
    relate(n,n+1,true);
    for rule in rules {
        let index=|key:&str|rule[key].as_u64().map(|v|v as usize);
        match rule["type"].as_str() {
            Some("parallel"|"perpendicular")=>if let (Some(a),Some(b))=(index("a"),index("b")) {relate(a,b,rule["type"]=="perpendicular");},
            Some("horizontal"|"vertical")=>if let Some(l)=index("l") {relate(l,if rule["type"]=="horizontal" {n}else{n+1},false);},
            _=>{},
        }
    }
    for (i,c) in written.iter().enumerate().filter(|(_,c)|c["type"]=="line") {
        let pinned=|key:&str|c[key].as_u64().and_then(|j|points.get(j as usize)).is_some_and(|p|p["fixed"]==true);
        if !pinned("a") || !pinned("b"){continue;}
        if let Piece::Line(a,b)=curves[i].piece {
            let (dx,dy)=(b[0]-a[0],b[1]-a[1]);let length=dx.hypot(dy);
            if length>1e-9 {if dy.abs()<=1e-9*length {relate(i,n,false);}else if dx.abs()<=1e-9*length {relate(i,n+1,false);}}
        }
    }
    let mut seen=vec![None;n+2];let mut pending=vec![(a,false)];
    while let Some((at,parity))=pending.pop() {
        if let Some(previous)=seen[at] {if previous!=parity{return false;}continue;}
        seen[at]=Some(parity);for &(next,turn) in &edges[at] {pending.push((next,parity^turn));}
    }
    seen[b]==Some(false)
}

/// Atomic graph conversion: an unknown operand, point state, rule or dimension keeps the
/// existing fixed sketch and a named loss. Callers must still verify the resulting solid.
pub(super) fn read<'a>(design:&Design<'_>,sketch:u64,feature:u64,curves:&[Curve],all:&'a [Parameter])->Result<(Value,Vec<&'a Parameter>,usize),String> {
    let (constraints,dimensions)=lists(design,sketch).ok_or("sketch rule-list layout not decoded")?;
    let mut pts=BTreeMap::new();let mut points=vec![json!({"id":"origin","pos":[0.,0.],"fixed":true})];let mut origins=0;let mut pinned=0;
    for id in design.refs_of(sketch,POINT) {
        let (pos,fixed,origin)=point(design,id,sketch).ok_or_else(||format!("point {id} identity or fixed state not decoded"))?;
        if fixed && !origin {pinned+=1;}
        let index=if origin {origins+=1;0}else{points.push(json!({"id":format!("p{id}"),"pos":pos.map(num),"fixed":fixed}));points.len()-1};pts.insert(id,index);
    }
    if origins!=1{return Err("source sketch origin is not unique".into());}
    let mut cs=BTreeMap::new();let mut written=Vec::new();
    for curve in curves {
        let id=curve.object;let d=design.bytes(id);let mut c=Cursor {d,p:fields(d).ok_or("curve fields missing")?};
        let value=match &curve.piece {
            Piece::Line(a,b) if design.class_version(id)==2=>{
                c.take(96).ok_or("line geometry missing")?;let end=local(design,&mut c).ok_or("line end missing")?;let start=local(design,&mut c).ok_or("line start missing")?;
                let (&i,&j)=(pts.get(&start).ok_or("line start point missing")?,pts.get(&end).ok_or("line end point missing")?);
                let pa:V2=serde_json::from_value(points[i]["pos"].clone()).map_err(|_|"point position missing")?;
                let pb:V2=serde_json::from_value(points[j]["pos"].clone()).map_err(|_|"point position missing")?;
                if !near(pa,*a,1e-6) || !near(pb,*b,1e-6){return Err("line point frame disagrees with sketch".into());}
                json!({"id":format!("l{id}"),"type":"line","a":i,"b":j})
            },
            Piece::Arc {c:center,r,sweep,..} if design.class_version(id)==0=>{
                c.take(96).ok_or("circle geometry missing")?;let source=local(design,&mut c).ok_or("circle centre missing")?;let &p=pts.get(&source).ok_or("circle point missing")?;
                let pos:V2=serde_json::from_value(points[p]["pos"].clone()).map_err(|_|"point position missing")?;
                if !near(pos,*center,1e-6){return Err("circle point frame disagrees with sketch".into());}
                if full(&curve.piece) {
                    if !matches!(design.reference(&mut c),Some(Ref::Null)) || !matches!(design.reference(&mut c),Some(Ref::Null)){return Err("full circle has endpoint references".into());}
                    json!({"id":format!("c{id}"),"type":"circle","c":p,"r":num(*r)})
                }else {
                    let end=local(design,&mut c).ok_or("arc end missing")?;let start=local(design,&mut c).ok_or("arc start missing")?;
                    let (&a,&b)=(pts.get(&start).ok_or("arc start point missing")?,pts.get(&end).ok_or("arc end point missing")?);
                    for (i,at) in [(a,0.),(b,1.)] {
                        let pos:V2=serde_json::from_value(points[i]["pos"].clone()).map_err(|_|"arc point position missing")?;
                        if !near(pos,curve.piece.at(at),1e-6){return Err("arc endpoint frame disagrees with sketch".into());}
                    }
                    if *sweep>0. {json!({"id":format!("a{id}"),"type":"arc","c":p,"a":a,"b":b})}
                    else {json!({"id":format!("a{id}"),"type":"arc","c":p,"a":b,"b":a,"reversed":true})}
                }
            },
            _=>return Err(format!("curve {id} endpoint graph not decoded")),
        };
        let flags=c.take(8).ok_or("curve construction flag missing")?;
        let construction=flags[7];if construction>1{return Err("curve construction flag not decoded".into());}
        let mut value=value;value["construction"]=json!(construction==1);cs.insert(id,written.len());written.push(value);
    }
    let mut rules=Vec::new();
    for id in constraints {
        let (kind,e)=operands(design,id,sketch).ok_or_else(||format!("constraint {id} operands not decoded"))?;
        let p=|k:usize|e.get(k).and_then(|id|pts.get(id)).copied();let c=|k:usize|e.get(k).and_then(|id|cs.get(id)).copied();
        let is_line=|i:usize|written[i]["type"]=="line";let is_circle=|i:usize|written[i]["type"]=="circle" || written[i]["type"]=="arc";
        let value=match (kind,e.len()) {
            (1,2) if p(0).is_some() && p(1).is_some()=>json!({"type":"coincident","p":p(0),"q":p(1)}),
            (1,2) if p(0).is_some() && c(1).is_some()=>json!({"type":"point_on_curve","p":p(0),"c":c(1)}),
            (1,2) if c(0).is_some() && p(1).is_some()=>json!({"type":"point_on_curve","p":p(1),"c":c(0)}),
            (0x40|0x80,1) if c(0).is_some_and(is_line)=>json!({"type":if kind==0x40 {"horizontal"}else{"vertical"},"l":c(0)}),
            (0x40|0x80,2) if p(0).is_some() && p(1).is_some()=>json!({"type":if kind==0x40 {"horizontal_points"}else{"vertical_points"},"p":p(0),"q":p(1)}),
            (0x10|0x20,2) if c(0).is_some_and(is_line) && c(1).is_some_and(is_line)=>json!({"type":if kind==0x10 {"parallel"}else{"perpendicular"},"a":c(0),"b":c(1)}),
            (0x4,2) if c(0).is_some_and(is_circle) && c(1).is_some_and(is_circle)=>json!({"type":"concentric","a":c(0),"b":c(1)}),
            (0x800,2) if c(0).is_some() && c(1).is_some() && written[c(0).unwrap()]["type"]==written[c(1).unwrap()]["type"]=>json!({"type":"equal","a":c(0),"b":c(1)}),
            (0x100,2) if c(0).is_some() && c(1).is_some() && !(c(0).is_some_and(is_line) && c(1).is_some_and(is_line))=>json!({"type":"tangent","a":c(0),"b":c(1)}),
            (0x1000,2) if p(0).is_some() && c(1).is_some_and(is_line)=>json!({"type":"midpoint","p":p(0),"l":c(1)}),
            (0x1000,2) if c(0).is_some_and(is_line) && p(1).is_some()=>json!({"type":"midpoint","p":p(1),"l":c(0)}),
            _=>return Err(format!("constraint {id} kind {kind:#x} not supported for its operands")),
        };
        let mut value=value;value["id"]=json!(format!("g{id}"));rules.push(value);
    }
    let mut parameters=Vec::new();
    for id in dimensions {
        let (mode,entities,parameter)=dimension(design,id,sketch,feature,all).ok_or_else(||format!("dimension {id} definition not decoded"))?;
        let value=parameter.value*MM;
        let mut rule=match (mode,entities.as_slice()) {
            (0x10000,[entity]) if cs.get(entity).is_some_and(|&i|written[i]["type"]=="circle" || written[i]["type"]=="arc")=>{
                let i=cs[entity];let source=&curves[i].piece;let Piece::Arc {r,..}=source else{return Err("diameter curve missing".into());};
                if (r*2.-value).abs()>1e-6{return Err("diameter disagrees with saved circle".into());}
                json!({"type":"diameter","c":i,"value":value})
            },
            (0x4000|0x400000|0x800000,[a,b]) if pts.contains_key(a) && pts.contains_key(b)=>{
                let (p,q)=(pts[a],pts[b]);let a:V2=serde_json::from_value(points[p]["pos"].clone()).map_err(|_|"dimension point missing")?;
                let b:V2=serde_json::from_value(points[q]["pos"].clone()).map_err(|_|"dimension point missing")?;
                let measured=match mode {0x400000=>(b[0]-a[0]).abs(),0x800000=>(b[1]-a[1]).abs(),_=> (b[0]-a[0]).hypot(b[1]-a[1])};
                if (measured-value).abs()>1e-6{return Err("distance disagrees with saved points".into());}
                // Native distance_x/y are signed; order the original operands to preserve positive source sizes.
                let reverse=(mode==0x400000 && b[0]<a[0]) || (mode==0x800000 && b[1]<a[1]);let (p,q)=if reverse {(q,p)}else{(p,q)};
                json!({"type":match mode {0x400000=>"distance_x",0x800000=>"distance_y",_=>"distance"},"p":p,"q":q,"value":value})
            },
            (0x4000,[a,b]) if (pts.contains_key(a) && cs.get(b).is_some_and(|&i|written[i]["type"]=="line"))
                || (pts.contains_key(b) && cs.get(a).is_some_and(|&i|written[i]["type"]=="line"))=>{
                let (p,l)=if pts.contains_key(a) {(pts[a],cs[b])}else{(pts[b],cs[a])};
                offset_rule(p,l,&points,curves,value)?
            },
            (0x4000,[a,b]) if [a,b].iter().all(|id|cs.get(id).is_some_and(|&i|written[i]["type"]=="line"))=>{
                let (a,b)=(cs[a],cs[b]);
                if !parallel(a,b,&rules,&written,&points,curves){return Err("offset lines have no decoded parallel relation".into());}
                let p=written[b]["a"].as_u64().ok_or("offset endpoint missing")? as usize;
                offset_rule(p,a,&points,curves,value)?
            },
            _=>return Err(format!("dimension {id} mode {mode:#x} or operands not supported")),
        };
        rule["id"]=json!(format!("d{id}"));rule["param"]=json!(parameter.name);rules.push(rule);parameters.push(parameter);
    }
    let source:Vec<_>=all.iter().filter(|p|p.item.is_some_and(|i|design.refs_of(i,SKETCH_FEATURE)==[feature]) && p.role.contains("Dimension")).collect();
    if source.iter().any(|p|!parameters.iter().any(|q|p.object==q.object)){return Err("a source dimension is absent from the decoded rule list".into());}
    Ok((json!({"points":points,"curves":written,"constraints":rules}),parameters,pinned))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn obj(id:u64,b:Vec<u8>)->Vec<u8> {[3u32.to_le_bytes().to_vec(),b"256".to_vec(),id.to_le_bytes().to_vec(),vec![0;4],b].concat()}
    fn reference(id:u64)->Vec<u8> {[vec![1],id.to_le_bytes().to_vec(),vec![0,0]].concat()}
    fn text(s:&str)->Vec<u8> {[(s.len() as u32).to_le_bytes().to_vec(),s.as_bytes().to_vec()].concat()}
    fn attrs()->Vec<u8> {[vec![1],1u32.to_le_bytes().to_vec(),text("EntityGenesis"),text("IntrinsicMetaTypeuint64"),4u64.to_le_bytes().to_vec()].concat()}
    fn fixture()->(HashMap<u64,Vec<u8>>,Vec<Curve>,Vec<Parameter>) {
        let mut sketch=attrs();sketch.extend(4u32.to_le_bytes());for c in "1_10".encode_utf16(){sketch.extend(c.to_le_bytes());}sketch.extend([0;8]);
        sketch.push(1);sketch.extend(1u32.to_le_bytes());sketch.extend(reference(40));sketch.push(1);sketch.extend(2u32.to_le_bytes());sketch.extend(reference(50));sketch.extend(reference(51));
        for i in [1,2,3,30,31]{sketch.extend(reference(i));}
        let point=|id,pos:[f64;2],fixed,origin|{
            let flags=if origin {[0,0,0,1,1,1,0,0]}else{[0,0,0,0,1,0,u8::from(fixed),0]};
            let mut b=attrs();b.extend(reference(90));b.extend(flags);for v in [pos[0]/MM,pos[1]/MM,0.] {b.extend(v.to_le_bytes());}b.extend(reference(10));obj(id,b)
        };
        let circle=|id,centre,radius:f64|{
            let mut b=attrs();for v in [0.2,0.3,0.,0.,0.,1.,1.,0.,0.,radius/MM,0.,TAU]{b.extend(v.to_le_bytes());}
            b.extend(reference(centre));b.extend([0,0]);b.extend([0;8]);b.extend(reference(10));obj(id,b)
        };
        let dimension=|id,item,curve|{
            let mut b=65536u64.to_le_bytes().to_vec();b.extend(reference(item));b.extend(1u32.to_le_bytes());b.extend(reference(curve));b.push(0);b.extend(obj(id,reference(10)));obj(id,b)
        };
        let mut con=vec![1];con.extend(2u32.to_le_bytes());for i in [30,31]{con.extend(reference(i));con.extend(1u32.to_le_bytes());}
        con.extend(attrs());con.extend(reference(10));con.extend(4u64.to_le_bytes());con.extend(2u32.to_le_bytes());con.extend(reference(31));con.extend(reference(30));con.push(0);
        let bytes=[(10,obj(10,sketch)),(1,point(1,[0.,0.],true,true)),(2,point(2,[2.,3.],true,false)),(3,point(3,[2.,3.],false,false)),
            (30,circle(30,2,5.)),(31,circle(31,3,2.)),(40,obj(40,con)),(50,dimension(50,60,30)),(51,dimension(51,61,31)),
            (60,obj(60,reference(20))),(61,obj(61,reference(20))),(20,obj(20,vec![])),(90,obj(90,vec![]))].into();
        let curves=[(30,5.),(31,2.)].map(|(object,r)|Curve {object,primary:Some(object),secondary:None,piece:Piece::Arc {c:[2.,3.],r,from:0.,sweep:TAU}}).to_vec();
        let params=[(70,60,"outer",10.),(71,61,"inner",4.)].map(|(object,item,name,value)|Parameter {
            object,item:Some(item),name:name.into(),value:value/MM,unit:"mm".into(),role:"Diameter Dimension-2".into(),expression:format!("{value} mm")}).to_vec();
        (bytes,curves,params)
    }
    fn design(bytes:&HashMap<u64,Vec<u8>>)->Design<'_> {
        Design {version:8,objects:bytes.iter().map(|(&i,b)|(i,b.as_slice())).collect(),ids:bytes.keys().copied().collect(),
            class:[(10,(SKETCH,18)),(1,(POINT,11)),(2,(POINT,11)),(3,(POINT,11)),(30,(CIRCLE,0)),(31,(CIRCLE,0)),
                (40,(CONSTRAINT,3)),(50,("664AD49F",0)),(51,("664AD49F",0)),(60,(ITEM,0)),(61,(ITEM,0)),(20,(SKETCH_FEATURE,0)),(90,("362B7EC3",0))].into()}
    }

    fn offset_fixture(reverse_line:bool,point_first:bool)->(HashMap<u64,Vec<u8>>,Vec<Curve>,Vec<Parameter>) {
        let (mut bytes,_,mut parameters)=fixture();
        let point=|id,pos:[f64;2],pinned| {
            let mut b=attrs();b.extend(reference(90));b.extend([0,0,0,0,1,0,u8::from(pinned),0]);
            for v in [pos[0]/MM,pos[1]/MM,0.] {b.extend(v.to_le_bytes());}b.extend(reference(10));obj(id,b)
        };
        for (id,pos,pinned) in [(2,[0.,0.],true),(3,[5.5,-1.],false),(4,[3.,4.],true)] {bytes.insert(id,point(id,pos,pinned));}
        let (a,b,start,end)=if reverse_line {([3.,4.],[0.,0.],4,2)}else{([0.,0.],[3.,4.],2,4)};
        let mut line=attrs();
        for v in [a[0]/MM,a[1]/MM,0.,(b[0]-a[0])/MM,(b[1]-a[1])/MM,0.,(b[0]-a[0])/5.,(b[1]-a[1])/5.,0.,0.,0.,1.] {line.extend(v.to_le_bytes());}
        line.extend(reference(end));line.extend(reference(start));line.extend([0,0,0,1,0,0,0,1]);line.extend(reference(10));bytes.insert(30,obj(30,line));
        let mut circle=attrs();for v in [0.55f64,-0.1,0.,0.,0.,1.,1.,0.,0.,0.1,0.,TAU] {circle.extend(v.to_le_bytes());}
        circle.extend(reference(3));circle.extend([0,0]);circle.extend([0,0,0,1,0,0,0,0]);circle.extend(reference(10));bytes.insert(31,obj(31,circle));
        let dim=|id,item,mode:u64,operands:[u64;2]| {
            let mut b=mode.to_le_bytes().to_vec();b.extend(reference(item));b.extend(2u32.to_le_bytes());
            for operand in operands {b.extend(reference(operand));}b.push(0);b.extend(obj(id,reference(10)));obj(id,b)
        };
        bytes.insert(50,dim(50,60,0x4000,if point_first {[3,30]}else{[30,3]}));
        bytes.insert(51,dim(51,61,0x400000,[1,3]));
        let mut sketch=attrs();sketch.extend(4u32.to_le_bytes());for c in "1_10".encode_utf16(){sketch.extend(c.to_le_bytes());}sketch.extend([0;8]);
        sketch.push(1);sketch.extend(0u32.to_le_bytes());sketch.push(1);sketch.extend(2u32.to_le_bytes());
        for id in [50,51,1,2,3,4,30,31] {sketch.extend(reference(id));}bytes.insert(10,obj(10,sketch));
        for (p,(name,value)) in parameters.iter_mut().zip([("offset",5.),("x",5.5)]) {
            p.name=name.into();p.value=value/MM;p.expression=format!("{value} mm");p.role="Linear Dimension-2".into();
        }
        let curves=vec![Curve {object:30,primary:Some(30),secondary:None,piece:Piece::Line(a,b)},
            Curve {object:31,primary:Some(31),secondary:None,piece:Piece::Arc {c:[5.5,-1.],r:1.,from:0.,sweep:TAU}}];
        (bytes,curves,parameters)
    }

    fn offset_design(bytes:&HashMap<u64,Vec<u8>>)->Design<'_> {
        let mut d=design(bytes);d.class.insert(4,(POINT,11));d.class.insert(30,(LINE,2));
        for id in [50,51] {d.class.insert(id,("8C780195",3));}d
    }

    fn parallel_offset_fixture(reverse_line:bool,reverse_operands:bool)->(HashMap<u64,Vec<u8>>,Vec<Curve>,Vec<Parameter>) {
        let (mut bytes,mut curves,parameters)=offset_fixture(reverse_line,false);
        let mut point=attrs();point.extend(reference(90));point.extend([0,0,0,0,1,0,0,0]);
        for v in [0.85f64,0.3,0.] {point.extend(v.to_le_bytes());}point.extend(reference(10));bytes.insert(5,obj(5,point));
        let mut line=attrs();for v in [0.55f64,-0.1,0.,0.3,0.4,0.,0.6,0.8,0.,0.,0.,1.] {line.extend(v.to_le_bytes());}
        line.extend(reference(5));line.extend(reference(3));line.extend([0,0,0,1,0,0,0,1]);line.extend(reference(10));bytes.insert(32,obj(32,line));
        curves.push(Curve {object:32,primary:Some(32),secondary:None,piece:Piece::Line([5.5,-1.],[8.5,3.])});
        for (id,kind) in [(40,0x10u64),(41,0x800)] {
            let mut b=vec![1];b.extend(2u32.to_le_bytes());for operand in [30,32] {b.extend(reference(operand));b.extend(1u32.to_le_bytes());}
            b.extend(attrs());b.extend(reference(10));b.extend(kind.to_le_bytes());b.extend(2u32.to_le_bytes());
            for operand in [30,32] {b.extend(reference(operand));}b.push(0);bytes.insert(id,obj(id,b));
        }
        let mut dim=0x4000u64.to_le_bytes().to_vec();dim.extend(reference(60));dim.extend(2u32.to_le_bytes());
        for id in if reverse_operands {[32,30]}else{[30,32]} {dim.extend(reference(id));}dim.push(0);dim.extend(obj(50,reference(10)));bytes.insert(50,obj(50,dim));
        let mut sketch=attrs();sketch.extend(4u32.to_le_bytes());for c in "1_10".encode_utf16(){sketch.extend(c.to_le_bytes());}sketch.extend([0;8]);
        sketch.push(1);sketch.extend(2u32.to_le_bytes());for id in [40,41] {sketch.extend(reference(id));}
        sketch.push(1);sketch.extend(2u32.to_le_bytes());for id in [50,51,1,2,3,4,5,30,31,32] {sketch.extend(reference(id));}
        bytes.insert(10,obj(10,sketch));(bytes,curves,parameters)
    }

    fn parallel_offset_design(bytes:&HashMap<u64,Vec<u8>>)->Design<'_> {
        let mut d=offset_design(bytes);d.class.insert(5,(POINT,11));d.class.insert(32,(LINE,2));d.class.insert(41,(CONSTRAINT,3));d
    }

    #[test]
    fn point_line_dimensions_preserve_operand_identity_and_validate_the_perpendicular_distance() {
        for reverse in [false,true] {for point_first in [false,true] {
            let (bytes,curves,parameters)=offset_fixture(reverse,point_first);
            let (sketch,params,pinned)=read(&offset_design(&bytes),10,20,&curves,&parameters).unwrap();
            let rule=&sketch["constraints"][0];assert_eq!(rule["type"],"point_line_distance");
            assert_eq!(rule["p"],2);assert_eq!(rule["l"],0);assert_eq!(rule["param"],"offset");
            assert_eq!(params.len(),2);assert_eq!(pinned,2);assert_eq!(sketch["curves"][0]["construction"],true);
            let mut wrong=parameters.clone();wrong[0].value=0.4;
            assert!(read(&offset_design(&bytes),10,20,&curves,&wrong).unwrap_err().contains("offset disagrees"));
        }}
    }

    #[test]
    fn line_line_offsets_require_parallelism_in_the_decoded_graph() {
        for reverse in [false,true] {for order in [false,true] {
            let (mut bytes,curves,params)=parallel_offset_fixture(reverse,order);
            let (sketch,_,_)=read(&parallel_offset_design(&bytes),10,20,&curves,&params).unwrap();
            assert_eq!(sketch["constraints"][2]["type"],"point_line_distance");
            // Keep the saved lines parallel but replace the source parallel rule
            // with another equality. Coordinates alone cannot justify conversion.
            let b=bytes.get_mut(&40).unwrap();let n=b.len();let at=n-1-22-4-8;b[at..at+8].copy_from_slice(&0x800u64.to_le_bytes());
            assert!(read(&parallel_offset_design(&bytes),10,20,&curves,&params).unwrap_err().contains("no decoded parallel relation"));
        }}
    }

    #[test]
    #[ignore="requires SOLIDCRAFT_CLI; checks point-line and proven line-line offsets with both operand orders, line directions and parameter edits"]
    fn decoded_point_line_offsets_move_a_hole_on_the_original_side() {
        let folder=std::env::temp_dir().join(format!("fusion-point-line-{}",std::process::id()));std::fs::create_dir_all(&folder).unwrap();
        for lines in [false,true] {for reverse in [false,true] {for point_first in [false,true] {
            let (bytes,curves,parameters)=if lines {parallel_offset_fixture(reverse,point_first)}else{offset_fixture(reverse,point_first)};
            let d=if lines {parallel_offset_design(&bytes)}else{offset_design(&bytes)};
            let (sketch,_,_)=read(&d,10,20,&curves,&parameters).unwrap();
            let mut h=History {params:parameters.iter().map(|p|json!({"name":p.name,"expr":p.expression,"unit":"mm"})).collect(),
                extrude_profiles:[(1,json!({"type":"curves","loops":[["c31"]]}))].into(),features:vec![
                    Feature::Sketch {name:"Offset hole".into(),plane:None,sketch},
                    Feature::Extrude {name:"Hole test cylinder".into(),sketch:0,points:vec![],distance:"2 mm".into(),positive:true,symmetric:false,operation:"new_body"}],..History::default()};
            h.distinct(&mut ["offset".to_string()].into());
            assert_eq!(h.written(1025,1)[0]["sketch"]["constraints"][if lines {2}else{0}]["param"],"offset_2");
            for offset in [5.,6.,4.] {
                h.params[0]["expr"]=json!(format!("{offset} mm"));
                let mut doc=autodesk_core::design::write(autodesk_core::design::Tree {components:vec![autodesk_core::design::Component {name:"Offset".into(),solids:vec![]}],occurrences:vec![]}).json;
                doc["params"]=json!(h.params);doc["features"]=json!(h.written(1025,1));
                let input=folder.join("document.json");let output=folder.join("result.json");std::fs::write(&input,doc.to_string()).unwrap();
                let result=std::process::Command::new(std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI")).env("RUST_LOG","warn")
                    .arg("--plugins-dir").arg(folder.join("plugins")).arg("eval").arg(input).arg("--quiet").arg("--json-out").arg(&output).output().unwrap();
                assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
                let reply:Value=serde_json::from_slice(&std::fs::read(output).unwrap()).unwrap();
                assert!(reply["timeline"].as_array().unwrap().iter().all(|f|f["error"].is_null() && f["warning"].is_null()),"{reply}");
                let bs=reply["bodies"].as_array().unwrap();assert_eq!(bs.len(),1);assert_eq!(bs[0]["closed"],true);
                assert!((bs[0]["volume_mm3"].as_f64().unwrap()-TAU).abs()<1e-6,"{reply}");
                let expected=(22.-5.*offset)/3.;
                assert!((bs[0]["center_of_mass"][0].as_f64().unwrap()-5.5).abs()<1e-6,"{reply}");
                assert!((bs[0]["center_of_mass"][1].as_f64().unwrap()-expected).abs()<1e-6,"{reply}");
            }
        }}}
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn source_graph_preserves_distinct_coincident_centres_and_parameter_ownership() {
        let (bytes,curves,params)=fixture();let mut d=design(&bytes);
        let (table,parameters,_)=read(&d,10,20,&curves,&params).unwrap();assert_eq!(table["points"].as_array().unwrap().len(),3);
        assert_ne!(table["curves"][0]["c"],table["curves"][1]["c"]);assert_eq!(table["constraints"][0]["type"],"concentric");
        assert_eq!(parameters.len(),2);assert_eq!(table["constraints"][1]["param"],"outer");
        let mut wrong=params.clone();wrong[0].value=0.8;assert!(read(&d,10,20,&curves,&wrong).unwrap_err().contains("diameter disagrees"));
        d.class.insert(40,(CONSTRAINT,4));assert!(read(&d,10,20,&curves,&params).is_err());
    }
    #[test]
    #[ignore="requires SOLIDCRAFT_CLI; checks decoded dimensions, concentricity, profile and renamed parameters after edits"]
    fn decoded_circle_graph_remains_live_after_renaming_and_diameter_edits() {
        let (bytes,curves,params)=fixture();let (sketch,_,_)=read(&design(&bytes),10,20,&curves,&params).unwrap();
        let mut h=History {params:params.iter().map(|p|json!({"name":p.name,"expr":p.expression,"unit":"mm"})).collect(),
            extrude_profiles:[(1,json!({"type":"curves","loops":[["c30"]]}))].into(),features:vec![
                Feature::Sketch {name:"Annulus".into(),plane:None,sketch},
                Feature::Extrude {name:"Tube".into(),sketch:0,points:vec![],distance:"3 mm".into(),positive:true,symmetric:false,operation:"new_body"}],..History::default()};
        h.distinct(&mut ["outer".to_string()].into());assert_eq!(h.written(500,37)[0]["sketch"]["constraints"][1]["param"],"outer_2");
        let folder=std::env::temp_dir().join(format!("fusion-graph-{}",std::process::id()));std::fs::create_dir_all(&folder).unwrap();
        for (outer,inner) in [(10.,4.),(12.,4.),(10.,8.)] {
            h.params[0]["expr"]=json!(format!("{outer} mm"));h.params[1]["expr"]=json!(format!("{inner} mm"));
            let mut document=autodesk_core::design::write(autodesk_core::design::Tree {components:vec![autodesk_core::design::Component {name:"Graph".into(),solids:vec![]}],occurrences:vec![]}).json;
            document["params"]=json!(h.params);document["features"]=json!(h.written(500,1));
            let input=folder.join("document.json");let output=folder.join("result.json");std::fs::write(&input,document.to_string()).unwrap();
            let result=std::process::Command::new(std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI")).env("RUST_LOG","warn")
                .arg("--plugins-dir").arg(folder.join("plugins")).arg("eval").arg(input).arg("--quiet").arg("--json-out").arg(&output).output().unwrap();
            assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
            let reply:Value=serde_json::from_slice(&std::fs::read(output).unwrap()).unwrap();let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1);let b=&bodies[0];assert_eq!(b["closed"],true);
            let expected=3.*std::f64::consts::PI*(outer*outer-inner*inner)/4.;assert!((b["volume_mm3"].as_f64().unwrap()-expected).abs()<1e-6,"{reply}");
            for (i,v) in [2.,3.,1.5].iter().enumerate(){assert!((b["center_of_mass"][i].as_f64().unwrap()-v).abs()<1e-6,"{reply}");}
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
