// Draws public/globe: the earth from above each country, with the country's own
// shape apart, for the phone's connection page. The results are committed, so
// this only runs again to change how they look. The maps are Natural Earth's,
// which are in the public domain.
//
//   npm i --no-save world-atlas@2 topojson-client@3 topojson-simplify@3 d3-geo@3 i18n-iso-countries@7
//   node scripts/globe.mjs public/globe
import fs from "fs"; import * as topo from "topojson-client"; import {presimplify,simplify,quantile} from "topojson-simplify"; import {geoOrthographic,geoPath,geoCentroid,geoArea,geoDistance,geoBounds} from "d3-geo"; import iso from "i18n-iso-countries";
const R=60, MAX=4.4, CLOSE=7.5, FIT=.5; const out=process.argv[2]; fs.mkdirSync(out,{recursive:true});
const save=(id,j)=>fs.writeFileSync(`${out}/${id}.js`,`export default ${j};\n`);
const src=JSON.parse(fs.readFileSync("node_modules/world-atlas/countries-50m.json"));
const pre=presimplify(src);
const at=q=>{const t=simplify(pre,q);return {lines:topo.mesh(t,t.objects.countries,(a,b)=>a!==b),land:topo.merge(t,t.objects.countries.geometries),c:topo.feature(t,t.objects.countries).features}};
const levels=[1,1.4,2,2.8,4.4,99].map(k=>[k,at(.3/Math.min(k,6)**2)]);
const all0=topo.feature(src,src.objects.countries).features;
const EXTRA={Kosovo:"xk"}; const code=f=>f.id?iso.numericToAlpha2(f.id)?.toLowerCase():EXTRA[f.properties.name];
const best={};for(const f of all0){const c=code(f);if(c&&(!best[c]||geoArea(f)>geoArea(best[c])))best[c]=f}const full=Object.values(best);
const polys=g=>g.type==="Polygon"?[g.coordinates]:g.coordinates; const P=c=>({type:"Polygon",coordinates:c});
const near=(a,b)=>{let m=9;const s=x=>x[0].filter((_,i)=>i%Math.ceil(x[0].length/60)===0);for(const p of s(a))for(const q of s(b))m=Math.min(m,geoDistance(p,q));return m};
const draw=(rot,k,geo,min)=>{const pr=geoOrthographic().rotate(rot).scale(R*k).translate([0,0]).clipAngle(k===1?90:Math.asin(1/k)*180/Math.PI).precision(.2);const path=geoPath(pr).digits(1);let d="";const b=[1e9,1e9,-1e9,-1e9];for(const c of polys(geo)){const g=P(c);if(path.area(g)<min)continue;const s=path(g);if(!s)continue;d+=s;const [[x,y],[X,Y]]=path.bounds(g);b[0]=Math.min(b[0],x);b[1]=Math.min(b[1],y);b[2]=Math.max(b[2],X);b[3]=Math.max(b[3],Y)}return [d,b.map(n=>+n.toFixed(1))]};
// The borders between countries, without the coasts.
const borders=(rot,k,geo)=>geoPath(geoOrthographic().rotate(rot).scale(R*k).translate([0,0]).clipAngle(k===1?90:Math.asin(1/k)*180/Math.PI).precision(.2)).digits(1)(geo)??"";
let total=0,n=0; const done={};
for(const f of full){const id=code(f);if(!id||id==="aq")continue;
 const all=polys(f.geometry).map(c=>[c,geoArea(P(c))]).sort((a,b)=>b[1]-a[1]);
 // The mainland, and islands close to it or to each other.
 const group=[all[0][0]],far=[];let rest=all.slice(1).filter(x=>x[1]>all[0][1]*.0015);for(let more=true;more;){more=false;rest=rest.filter(x=>{if(group.some(g=>near(g,x[0])<.075)){group.push(x[0]);more=true;return false}return true})}
 const G={type:"MultiPolygon",coordinates:group};const c=geoCentroid(G);
 // How far it reaches from its middle, and how close to look.
 const cp=geoPath(geoOrthographic().rotate([-c[0],-c[1]]).scale(1).translate([0,0]));const [[x0,y0],[x1,y1]]=cp.bounds(G);const reach=Math.max(x1-x0,y1-y0)/2;
 const mid=geoOrthographic().rotate([-c[0],-c[1]]).scale(1).translate([0,0]).invert([(x0+x1)/2,(y0+y1)/2]);
 const k=Math.max(1,Math.min(Math.max(MAX,Math.min(CLOSE,12/R/reach)),FIT/reach)); const rot=[-mid[0],-mid[1]];
 const L=levels.find(l=>k<=l[0])[1];const s=L.c.find(x=>code(x)===id&&x.properties.name===f.properties.name);
 const mine=s&&s.geometry?polys(s.geometry):[]; const isNear=c=>group.some(g=>near(g,c)<.02); const main={type:"MultiPolygon",coordinates:mine.filter(isNear)}, others={type:"MultiPolygon",coordinates:mine.filter(c=>!isNear(c))};
 const [land]=draw(rot,k,L.land,1.5);
 let [d,b]=draw(rot,k,main,.05); const [o,ob]=draw(rot,k,others,1.5);
 const w=b[2]-b[0],h=b[3]-b[1]; const r={k:+k.toFixed(2),land,lines:borders(rot,k,L.lines),flags:[]};
 // Too small for a flag to be made out: a round one marks the place.
 if(!d||Math.max(w,h)<15||w*h<130)r.dot=1;else r.flags.push([d,...b]);
 if(!r.dot&&o)r.flags.push([o,...ob]);
 const j=JSON.stringify(r);save(id,j);total+=j.length;n++;done[id]=[r.k,r.dot?"dot":Math.round(w)+"x"+Math.round(h),j.length];
}
const L=levels[0][1];const j=JSON.stringify({k:1,land:draw([-15,-25],1,L.land,.6)[0],lines:borders([-15,-25],1,L.lines),flags:[]});save("world",j);
console.log(`${n} countries, ${total>>10} KB`);
