/* PlusTune trace viewer. An SVG instrument with no external dependencies. */
(function () {
  'use strict';
  const NS = 'http://www.w3.org/2000/svg';
  const active = new WeakMap();
  let serial = 0;
  const fmt = (n, precision = 2) => {
    if (!Number.isFinite(n)) return '—';
    if (n !== 0 && (Math.abs(n) >= 1e6 || Math.abs(n) < 1e-4)) return n.toExponential(2);
    return new Intl.NumberFormat(undefined, { maximumFractionDigits: precision, useGrouping: false }).format(n === 0 ? 0 : n);
  };
  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }
  function svg(tag, attrs = {}, text) {
    const node = document.createElementNS(NS, tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  function cleanSamples(values, includeTarget = true) {
    if (!Array.isArray(values)) return [];
    const rows = [];
    let lastTime = -Infinity;
    for (const sample of values) {
      if (!sample || ![sample.time, sample.position, sample.output].every(Number.isFinite) ||
          includeTarget && !Number.isFinite(sample.target) ||
          sample.time <= lastTime || Math.abs(sample.output) > 127.00001) return [];
      lastTime = sample.time;
      rows.push({ time: sample.time, position: sample.position, target: includeTarget ? sample.target : 0, output: sample.output });
    }
    return rows;
  }
  function bounds(values) {
    let lo = 0, hi = 0;
    for (const v of values) {
      if (Number.isFinite(v)) { lo = Math.min(v, lo); hi = Math.max(v, hi); }
    }
    if (hi - lo < 1e-7) { lo -= .5; hi += .5; }
    const rough = (hi - lo) / 3.65;
    const order = 10 ** Math.floor(Math.log10(rough));
    const k = rough / order;
    const step = (k <= 1 ? 1 : k <= 2 ? 2 : k <= 2.5 ? 2.5 : k <= 5 ? 5 : 10) * order;
    const bottom = Math.floor(lo / step) * step;
    const top = Math.max(bottom + step, Math.ceil(hi / step) * step);
    return { bottom, top, step, count: Math.max(1, Math.min(8, Math.round((top - bottom) / step))) };
  }
  function nearest(samples, t) {
    let l = 0, r = samples.length - 1;
    while (l < r) {
      const m = Math.floor((l+r) / 2);
      if (samples[m].time < t) l = m+1;
      else r = m;
    }
    return l > 0 && t-samples[l-1].time < samples[l].time-t ? l-1 : l;
  }
  function containerFrom(input) {
    return typeof input === 'string' ? document.getElementById(input) : input;
  }
  function mount(input, model) {
    const target = containerFrom(input);
    if (!target) return () => {};
    const previous = active.get(target);
    if (previous) previous();
    const { samples, baseline, unit, calibration, settlingTime, settled } = model;
    const id = 'pt-trace-' + (++serial);
    const root = el('section','pt-chart');
    const top = el('div','pt-chart-header');
    const title = el('h3','pt-chart-title',calibration ? 'Measured step test' : 'Predicted movement');
    title.id = id + '-label';
    root.setAttribute('aria-labelledby', title.id);
    const legend = el('div','pt-chart-legend');
    top.append(title, legend);
    root.append(top);
    target.replaceChildren(root);

    const swatch = (label, style, dotted = false, dashed = false) => {
      const item = el('span','pt-chart-legend-item');
      const stroke = el('span','pt-chart-swatch ' + style + (dotted ? ' is-dotted' : '') + (dashed ? ' is-dashed' : ''));
      stroke.setAttribute('aria-hidden','true');
      item.append(stroke,el('span','',label));
      return item;
    };
    legend.append(swatch(calibration ? 'Measured' : 'Position', 'is-position'));
    if (!calibration) legend.append(swatch('Target', 'is-target',false,true));
    let compare = baseline.length >= 2;
    const compareControl = document.createElement('input');
    if (compare) {
      const label = el('label','pt-chart-toggle');
      compareControl.type='checkbox'; compareControl.checked=true;
      compareControl.setAttribute('aria-label',calibration ? 'Show fitted model trace' : 'Show baseline trace');
      label.append(compareControl,swatch(calibration ? 'Model fit' : 'Baseline','is-compare',true));
      label.title = calibration ? 'Show or hide predictions from the fitted plant' : 'Show or hide predictions with the original gains';
      legend.append(label);
    }
    legend.append(swatch('Output','is-output'));

    if (samples.length < 2) {
      const placeholder = el('div','pt-chart-empty');
      const glyph = svg('svg',{viewBox:'0 0 44 28',width:38,height:25,'aria-hidden':'true'});
      glyph.append(svg('path',{d:'M1 14H11L16 3L23 25L28 7L33 14H43',fill:'none',stroke:'currentColor','stroke-width':1.5,'stroke-linejoin':'round'}));
      placeholder.append(glyph, el('strong','',calibration ? 'No calibration samples' : 'No response yet'),
        el('span','',calibration ? 'Import a recorded step test to inspect the model fit.' : 'Run the tuner to plot position and motor output.'));
      root.append(placeholder);
      const clear = () => { if (active.get(target) === clear) active.delete(target); };
      active.set(target,clear); return clear;
    }

    const start = samples[0].time, end = samples[samples.length-1].time;
    const inspector = el('div','pt-chart-inspector');
    inspector.tabIndex=0;
    inspector.setAttribute('role','slider');
    inspector.setAttribute('aria-label', calibration ? 'Inspect calibration sample' : 'Inspect predicted response sample');
    inspector.setAttribute('aria-valuemin','0');
    inspector.setAttribute('aria-valuemax',String(samples.length-1));
    inspector.setAttribute('aria-valuenow','0');
    inspector.setAttribute('aria-orientation','horizontal');
    const graph = svg('svg',{class:'pt-chart-svg',role:'img','aria-labelledby':id+'-label '+id+'-summary'});
    const desc = svg('desc',{id:id+'-summary'},calibration ?
      'Recorded movement and a fitted plant prediction, with applied motor commands.' :
      'Tuned predicted position, a dashed target, optional dotted baseline, aligned motor command graph and settling marker.');
    graph.append(desc);
    inspector.append(graph);
    root.append(inspector);
    const footer = el('div','pt-chart-footer');
    const readout = el('span','pt-chart-readout','Hover or use ← / → to inspect samples');
    const timeLabel=el('span','pt-chart-time','Time (s)');
    footer.append(readout,timeLabel);
    root.append(footer);
    let chosen = null, x0=0, x1=1, width=600;
    let cursor = null, dot = null, motorDot = null, compareDot=null, coordinate=null;
    let closed=false;

    function syncInspector() {
      const current = chosen === null ? 0 : chosen;
      const s = samples[current];
      const moment = fmt(s.time-start) + ' s';
      const positionText = (calibration ? 'Measured ' : 'Position ') + fmt(s.position) + ' ' + unit;
      const baselinePoint = compare && baseline.length >= 2 ? baseline[nearest(baseline,s.time)] : null;
      const analogous = baselinePoint ? ' · ' + (calibration ? 'Fit ' : 'Baseline ') + fmt(baselinePoint.position) + ' ' + unit : '';
      const detail = moment + ' · ' + positionText + analogous + ' · command ' + fmt(s.output,1);
      inspector.setAttribute('aria-valuenow',String(current));
      inspector.setAttribute('aria-valuetext',detail);
      if (chosen === null) {
        readout.textContent='Hover or use ← / → to inspect samples';
        if (cursor) cursor.setAttribute('visibility','hidden');
        if (dot) dot.setAttribute('visibility','hidden');
        if (motorDot) motorDot.setAttribute('visibility','hidden');
        if (compareDot) compareDot.setAttribute('visibility','hidden');
        return;
      }
      readout.textContent=detail;
      if (!coordinate) return;
      const xx=coordinate.x(s.time);
      cursor.setAttribute('x1',xx);cursor.setAttribute('x2',xx);cursor.setAttribute('visibility','visible');
      dot.setAttribute('cx',xx);dot.setAttribute('cy',coordinate.y(s.position));dot.setAttribute('visibility','visible');
      motorDot.setAttribute('cx',xx);motorDot.setAttribute('cy',coordinate.motorY(s.output));motorDot.setAttribute('visibility','visible');
      if (compareDot) {
        if (baselinePoint) {
          compareDot.setAttribute('cx',coordinate.x(baselinePoint.time));
          compareDot.setAttribute('cy',coordinate.y(baselinePoint.position));
          compareDot.setAttribute('visibility','visible');
        } else compareDot.setAttribute('visibility','hidden');
      }
    }
    function redraw() {
      if (closed) return;
      // Keep the plot readable rather than shrinking fonts along with the view box.
      width=Math.max(280,Math.round(inspector.clientWidth || target.clientWidth || 600));
      const plotH=width<400 ? 154 : 166, height=plotH+122;
      const margin=width<400 ? 47 : 56;
      const plot={left:margin,right:width-12,top:26,bottom:26+plotH};
      const output={left:plot.left,right:plot.right,top:plot.bottom+31,bottom:plot.bottom+68};
      x0=plot.left;x1=plot.right;
      const vals=[];
      for (const s of samples) { vals.push(s.position); if (!calibration) vals.push(s.target); }
      if (compare) for (const s of baseline) vals.push(s.position);
      const axis=bounds(vals);
      const x=t=>plot.left+(t-start)/(end-start)*(plot.right-plot.left);
      const y=v=>plot.bottom-(v-axis.bottom)/(axis.top-axis.bottom)*(plot.bottom-plot.top);
      const motorY=v=>(output.top+output.bottom)/2-v/254*(output.bottom-output.top);
      coordinate={x,y,motorY};
      graph.setAttribute('viewBox',`0 0 ${width} ${height}`);
      graph.setAttribute('height',String(height));
      graph.replaceChildren(desc);
      const defs=svg('defs');
      const posClip=svg('clipPath',{id:id+'-position'});
      posClip.append(svg('rect',{x:plot.left-1,y:plot.top-1,width:plot.right-plot.left+2,height:plot.bottom-plot.top+2}));
      const effortClip=svg('clipPath',{id:id+'-motor'});
      effortClip.append(svg('rect',{x:output.left-1,y:output.top-1,width:output.right-output.left+2,height:output.bottom-output.top+2}));
      defs.append(posClip,effortClip);graph.append(defs);
      function line(x1,y1,x2,y2,cls) {
        graph.append(svg('line',{x1,y1,x2,y2,class:cls}));
      }
      function label(s,xx,yy,align='start',cls='pt-chart-axis-label') {
        graph.append(svg('text',{x:xx,y:yy,'text-anchor':align,class:cls,'dominant-baseline':'middle'},s));
      }
      label((calibration ? 'Travel (' : 'Position (')+unit+')',plot.left,10,'start','pt-chart-axis-title');
      label('Motor command',plot.left,output.top-14,'start','pt-chart-axis-title');
      for (let i=0;i<=axis.count;i++) {
        const v=axis.bottom+i*axis.step,yy=y(v);
        line(plot.left,yy,plot.right,yy,'pt-chart-grid');
        label(fmt(v,Math.max(0,Math.min(4,1+Math.ceil(-Math.log10(axis.step))))),plot.left-8,yy,'end');
      }
      [-127,0,127].forEach(v=>{
        const yy=motorY(v);
        line(output.left,yy,output.right,yy,'pt-chart-grid');
        label(v===127?'+127':v===-127?'−127':'0',output.left-8,yy,'end');
      });
      const divisions=width<400?3:5;
      for(let i=0;i<=divisions;i++) {
        const t=start+(end-start)*i/divisions;
        const xx=x(t);
        line(xx,plot.top,xx,plot.bottom,'pt-chart-grid');
        line(xx,output.top,xx,output.bottom,'pt-chart-grid');
        label(fmt(t-start,3),xx,output.bottom+14,i===0?'start':i===divisions?'end':'middle');
      }
      if (settled && Number.isFinite(settlingTime) && settlingTime+start >= start && settlingTime+start <= end) {
        const xx=x(start+settlingTime);
        line(xx,plot.top,xx,plot.bottom,'pt-chart-settle-line');
        const tx=Math.min(plot.right-2,Math.max(plot.left+108,xx));
        label('Settled',tx,10,tx>plot.right-53?'end':'start','pt-chart-settle-label');
      }
      function path(rows,key,scale,step=false) {
        let out='';
        for (let i=0;i<rows.length;i++) {
          const sample=rows[i];
          const xx=x(sample.time).toFixed(2), yy=scale(sample[key]).toFixed(2);
          out += i===0?`M${xx},${yy}`:step?`H${xx}V${yy}`:`L${xx},${yy}`;
        }
        return out;
      }
      const group=svg('g',{'clip-path':`url(#${id}-position)`});
      group.append(svg('path',{class:'pt-chart-position',d:path(samples,'position',y)}));
      if(compare && baseline.length>=2) group.append(svg('path',{class:'pt-chart-compare',d:path(baseline,'position',y)}));
      if(!calibration) group.append(svg('path',{class:'pt-chart-target',d:path(samples,'target',y,true)}));
      graph.append(group);
      const motorGroup=svg('g',{'clip-path':`url(#${id}-motor)`});
      motorGroup.append(svg('path',{class:'pt-chart-output',d:path(samples,'output',motorY,true)}));
      graph.append(motorGroup);
      cursor=svg('line',{class:'pt-chart-cursor',x1:0,y1:plot.top,x2:0,y2:output.bottom,visibility:'hidden'});
      dot=svg('circle',{class:'pt-chart-dot is-position',cx:0,cy:0,r:3.8,visibility:'hidden'});
      motorDot=svg('circle',{class:'pt-chart-dot is-output',cx:0,cy:0,r:3.3,visibility:'hidden'});
      compareDot=svg('circle',{class:'pt-chart-dot is-compare',cx:0,cy:0,r:3.2,visibility:'hidden'});
      graph.append(cursor,dot,motorDot,compareDot);
      syncInspector();
    }
    function pointer(e) {
      const r=graph.getBoundingClientRect();
      if(r.width===0) return;
      const px=(e.clientX-r.left)*width/r.width;
      if (px<x0 || px>x1) { chosen=null; }
      else chosen=nearest(samples,start+(end-start)*(px-x0)/(x1-x0));
      syncInspector();
    }
    function key(e) {
      const map={ArrowLeft:-1,ArrowDown:-1,ArrowRight:1,ArrowUp:1,PageDown:-10,PageUp:10};
      if(e.key in map) chosen=Math.min(samples.length-1,Math.max(0,(chosen??0)+map[e.key]));
      else if(e.key==='Home') chosen=0;
      else if(e.key==='End') chosen=samples.length-1;
      else if(e.key==='Escape') chosen=null;
      else return;
      e.preventDefault();syncInspector();
    }
    graph.addEventListener('pointermove',pointer);
    graph.addEventListener('pointerdown',pointer);
    graph.addEventListener('pointerleave',()=>{
      if(document.activeElement!==inspector) {chosen=null;syncInspector();}
    });
    inspector.addEventListener('keydown',key);
    inspector.addEventListener('focus',()=>{if(chosen===null){chosen=0;syncInspector();}});
    compareControl.addEventListener('change',()=>{compare=compareControl.checked;redraw();});
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(redraw) : null;
    if(observer) observer.observe(inspector);
    else window.addEventListener('resize',redraw);
    redraw();
    const clear=()=>{
      closed=true;
      observer?.disconnect();
      if(!observer)window.removeEventListener('resize',redraw);
      if(active.get(target)===clear)active.delete(target);
    };
    active.set(target,clear);
    return clear;
  }
  window.PlusTuneCharts = Object.freeze({
    renderResponse(target, {samples=[],baselineSamples=[],unit='units',settlingTime=null,settled=false}={}) {
      return mount(target,{samples:cleanSamples(samples),baseline:cleanSamples(baselineSamples),unit:String(unit),calibration:false,settlingTime,settled});
    },
    renderCalibration(target, {trace=[],unit='units'}={}) {
      let samples=[],baseline=[];
      if(Array.isArray(trace) && trace.length>=2 && trace.every(s=>s && [s.time,s.position,s.predicted,s.output].every(Number.isFinite))) {
        const p0=trace[0].position, f0=trace[0].predicted, t0=trace[0].time;
        samples=cleanSamples(trace.map(s=>({time:s.time-t0,target:0,position:s.position-p0,output:s.output})),false);
        baseline=cleanSamples(trace.map(s=>({time:s.time-t0,target:0,position:s.predicted-f0,output:s.output})),false);
      }
      return mount(target,{samples,baseline,unit:String(unit),calibration:true,settlingTime:null,settled:false});
    }
  });
})();
