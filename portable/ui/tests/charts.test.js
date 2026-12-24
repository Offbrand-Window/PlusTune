'use strict';
const api=window.PlusTuneCharts;
const plot=document.getElementById('plot');
const sample=Array.from({length:201},(_,i)=>{
  const t=i*.02;
  return {time:t,target:24,position:24*(1-Math.exp(-4*t)*(Math.cos(7*t)+4/7*Math.sin(7*t))),output:60*Math.exp(-3*t)*Math.cos(7*t)};
});
const baseline=sample.map(s=>({...s,position:s.position*(1-.4*Math.exp(-s.time))}));
const measured=sample.map(s=>({time:s.time+9,position:s.position+15,predicted:s.position+15-.5*Math.sin(s.time*5),output:s.output}));
function test(condition,label) { if(!condition) throw new Error(label); }
try {
  api.renderResponse(plot,{samples:sample,baselineSamples:baseline,unit:'in',settlingTime:1.2,settled:true});
  test(plot.querySelector('.pt-chart-position').getAttribute('d').startsWith('M'),'Position path absent');
  test(plot.querySelector('.pt-chart-target'),'Target path absent');
  test(plot.querySelector('.pt-chart-settle-line'),'Settled marker absent');
  test(plot.querySelector('.pt-chart-output').getAttribute('d').includes('H'),'Held motor-output path absent');
  test(plot.querySelector('.pt-chart-compare'),'Baseline absent');
  const toggle=plot.querySelector('input[type=checkbox]');
  toggle.click();
  test(!plot.querySelector('.pt-chart-compare'),'Baseline did not hide');
  toggle.click();
  test(plot.querySelector('.pt-chart-compare'),'Baseline did not restore');
  const inspect=plot.querySelector('[role=slider]');
  inspect.dispatchEvent(new KeyboardEvent('keydown',{key:'End',bubbles:true}));
  test(inspect.getAttribute('aria-valuenow')==='200','End did not inspect last sample');
  test(plot.querySelector('.pt-chart-cursor').getAttribute('visibility')==='visible','Sample cursor did not display');
  inspect.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowLeft',bubbles:true}));
  test(inspect.getAttribute('aria-valuenow')==='199','Arrow did not inspect adjacent sample');
  inspect.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
  test(plot.querySelector('.pt-chart-cursor').getAttribute('visibility')==='hidden','Escape did not clear cursor');
  api.renderCalibration('cal',{trace:measured,unit:'°'});
  const cal=document.getElementById('cal');
  test(cal.querySelector('.pt-chart-title').textContent==='Measured step test','Missing calibration label');
  test(!cal.querySelector('.pt-chart-target'),'Calibration incorrectly renders a target');
  test(cal.querySelector('input[type=checkbox]').getAttribute('aria-label')==='Show fitted model trace','Fit toggle mislabeled');
  api.renderResponse('empty',{samples:[{time:0,target:1,position:NaN,output:0}]});
  test(document.querySelector('#empty .pt-chart-empty'),'Invalid trace did not become empty');
  api.renderResponse('empty',{samples:sample,unit:'in',settled:false});
  test(!document.querySelector('#empty .pt-chart-settle-line'),'Unsettled trial got marker');
  api.renderResponse('empty',{});
  test(document.querySelector('#empty .pt-chart-empty'),'Rerender did not replace previous chart');
  document.getElementById('test-result').textContent='PASS: paths, baseline switch, keyboard inspection, calibration provenance, invalid data and repeated mounts.';
  document.body.dataset.test='pass';
} catch(error) {
  document.getElementById('test-result').textContent='FAIL: '+error.message;
  document.body.dataset.test='fail';
}
