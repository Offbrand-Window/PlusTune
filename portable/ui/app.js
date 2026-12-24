(() => {
  "use strict";
  const $ = id => document.getElementById(id);
  const token = location.hash.slice(1);
  const modes = {
    static: ["Fixed PID", "One gain set across all targets."],
    motionSetpoint: ["Motion setpoint", "Hold gains for each motion phase."],
    errorMagnitude: ["Error magnitude", "Blend gains as the remaining error changes."]
  };
  const axes = {
    distance: {unit:"in", units:"inches", label:"Drive", targets:"12, 24, 48", velocity:60},
    angle: {unit:"°", units:"continuous degrees", label:"Turn", targets:"30, 90, 135", velocity:260},
    mechanism: {unit:"units", units:"calibrated units", label:"Mechanism", targets:"10, 30, 50", velocity:75}
  };
  let axis = "distance", session = null, fit = null, fitName = "", fitAxis = "";
  let busy = null, captureActive = false, captureCSV = null, capturePending = false, stopped = false, operation = 0;
  let timer = null, computeRequest = null, capturePolling = false;
  const all = selector => Array.from(document.querySelectorAll(selector));
  const setText = (id,value) => { $(id).textContent = String(value ?? ""); };
  const setHidden = (id,hidden) => { $(id).hidden = hidden; };
  const fmt = (value, digits=3) => {
    if (!Number.isFinite(value)) return "—";
    if (value !== 0 && Math.abs(value) < 10 ** -digits) return Number(value.toPrecision(2)).toString();
    return value.toLocaleString(undefined,{maximumFractionDigits:digits});
  };
  function status(text) {
    setText("status",text);
    $("status").title = text;
  }
  function problem(text) {
    setText("problem",text);
    setHidden("problem",!text);
    if (text) status(text);
  }
  function source() {
    if (!fit || fitAxis !== axis) return "Manual plant model";
    const identical = ["velocity","tau","deadzone"].every((id,i)=>Number($(id).value) === [fit.maxVelocity,fit.timeConstant,fit.deadzone][i]);
    return (identical ? "Fitted: " : "Edited fit: ") + fitName;
  }
  function readSettings() {
    const val = (id,label) => {
      if (!$(id).value.trim()) throw Error("Enter a finite number for "+label+".");
      const n=Number($(id).value);
      if (!Number.isFinite(n)) throw Error("Enter a finite number for "+label+".");
      return n;
    };
    const targetStrings=$("targets").value.split(",").map(x=>x.trim());
    if (targetStrings.length<1 || targetStrings.length>12 || targetStrings.some(v=>!v || !Number.isFinite(Number(v)) || Math.abs(Number(v))<0.05 || Math.abs(Number(v))>2000))
      throw Error("Enter 1–12 nonzero signed targets separated by commas (magnitudes 0.05 to 2000).");
    const r={
      mode:$("mode").value,targets:targetStrings.map(Number),
      maxVelocity:val("velocity","full speed"),timeConstant:val("tau","time constant"),deadzone:val("deadzone","deadzone"),
      dt:0.01,maxOutput:val("cap","output limit"),duration:val("duration","duration"),
      initial:{kp:val("kp","P"),ki:val("ki","I"),kd:val("kd","D")},budget:val("budget","budget")
    };
    return r;
  }
  async function api(path, options={}) {
    if (!token) throw Error("Launch PlusTune to start a private session.");
    const headers = new Headers(options.headers || {});
    headers.set("X-PlusTune-Token",token);
    const response=await fetch(path,{...options,headers,cache:"no-store",credentials:"same-origin",redirect:"error"});
    if (!response.ok) {
      let data;
      try {data=await response.json();} catch (_) {}
      throw Error(data?.error || "Local service returned status "+response.status+".");
    }
    return response.json();
  }
  function post(path, body) {
    return api(path,{method:"POST",headers:{"Content-Type":"application/json"},body:body===undefined ? undefined : JSON.stringify(body)});
  }
  function update() {
    const blocked = stopped || !token || !!busy || captureActive || capturePending;
    $("inputs").disabled=blocked;
    $("run").disabled=stopped || !token || captureActive || capturePending || busy==="cancel";
    $("run").textContent=busy==="cancel" ? "Cancelling…" : busy ? "Cancel" : "▷  Run autotune";
    for(const id of ["import-click","fit-example","fit-run","capture-start"]) $(id).disabled=blocked;
    $("capture-stop").disabled=stopped || capturePending;
    $("port").disabled=blocked; $("pros").disabled=blocked;
    setHidden("capture-start",captureActive);
    setHidden("capture-stop",!captureActive);
    setHidden("capture-save",!captureCSV || captureActive || capturePending);
    setHidden("capture-fit",!captureCSV || captureActive || capturePending);
    $("capture-fit").disabled=blocked;
    for(const id of ["export-copy","export-cpp","export-csv","export-json","copy-code"]) $(id).disabled=!session || stopped || !!busy;
    $("shutdown").disabled=stopped || !token;
    setText("plant-source",source());
    let changed=false;
    if(session) {
      try {changed=axis!==session.axis || source()!==session.source || JSON.stringify(readSettings())!==JSON.stringify(session.request);}
      catch(_){changed=true;}
    }
    for(const el of all(".stale"))el.hidden=!changed;
  }
  function selectTab(name,focus=false) {
    for(const section of ["response","telemetry","gains"]) {
      const selected=section===name;
      const tab=$("tab-"+section);
      tab.setAttribute("aria-selected",String(selected)); tab.tabIndex=selected?0:-1;
      setHidden(section,!selected);
      if(selected && focus)tab.focus();
    }
    if(name==="response" && session)renderTrial();
    if(name==="telemetry" && fit)renderFit();
  }
  for (const name of ["response","telemetry","gains"]) {
    $("tab-"+name).addEventListener("click",()=>selectTab(name));
    $("tab-"+name).addEventListener("keydown",event=>{
      const list=["response","telemetry","gains"],index=list.indexOf(name);
      let target;
      if(event.key==="ArrowRight")target=list[(index+1)%3];
      if(event.key==="ArrowLeft")target=list[(index+2)%3];
      if(event.key==="Home")target=list[0];
      if(event.key==="End")target=list[2];
      if(target){event.preventDefault();selectTab(target,true);}
    });
  }
  $("view-gains").addEventListener("click",()=>selectTab("gains",true));
  $("mode").addEventListener("change",()=>{setText("mode-hint",modes[$("mode").value][1]);update();});
  for(const radio of all("input[name=axis]"))radio.addEventListener("change",()=>{
    if (!radio.checked || radio.value===axis)return;
    axis=radio.value;fit=null;fitName="";fitAxis="";setHidden("fitted-model",true);
    $("targets").value=axes[axis].targets;$("velocity").value=axes[axis].velocity;$("tau").value="0.20";$("deadzone").value="5";
    setText("target-label","Targets ("+axes[axis].unit+")");setText("velocity-label","Full speed ("+axes[axis].unit+"/s)");setText("file-unit",axes[axis].units);update();
  });
  $("settings").addEventListener("input",update);

  function trials(){return session?[...session.result.trials,...(session.result.validationTrials||[])]:[];}
  function renderTrial() {
    const t=trials()[Number($("trial").value)];if(!t||!session)return;
    const unit=axes[session.axis].unit;
    setText("settle-value",t.settled?fmt(t.settlingTime)+" s":"Not settled");
    setText("overshoot-value",fmt(Math.abs(t.overshoot))+" "+unit);
    setText("error-value",fmt(Math.abs(t.finalError),5)+" "+unit);
    setText("peak-value",fmt(t.peakOutput)+" / 127");
    window.PlusTuneCharts.renderResponse($("response-chart"),{samples:t.samples,baselineSamples:t.baselineSamples||[],unit,settlingTime:t.settled?t.settlingTime:null,settled:t.settled});
  }
  $("trial").addEventListener("change",renderTrial);
  function renderSession() {
    setHidden("response-empty",false);setHidden("gains-empty",false);
    setHidden("response-data",!session);setHidden("gains-data",!session);
    if(!session)return;
    setHidden("response-empty",true);setHidden("gains-empty",true);
    const {result,request}=session, unit=axes[session.axis].unit;
    const menu=$("trial");
    menu.replaceChildren();
    trials().forEach((t,i)=>{
      const opt=document.createElement("option");
      opt.value=String(i);opt.textContent=fmt(t.target)+" "+unit+(i>=result.trials.length?" · intermediate":"");menu.append(opt);
    });
    menu.value="0";
    setText("trial-mode",modes[request.mode][0]+" · simulated");
    setText("evaluation-count",result.knots.length+" gain "+(result.knots.length===1?"set":"sets")+" · "+result.evaluations+" evaluations");
    const improvement=result.baselineScore>1e-10 ? 100*(result.baselineScore-result.score)/result.baselineScore : null;
    setText("improvement",improvement===null?"":fmt(Math.abs(improvement),1)+"% "+(improvement>=0?"lower":"higher")+" modeled cost than starting PID across tuning trials.");
    for(const el of all(".run-warning"))el.textContent=result.warning||"";
    for(const el of all(".provenance"))el.textContent="Model: "+session.source+". Predictions are not hardware measurements.";
    setText("gains-mode",modes[request.mode][0]);setText("knot-label",request.mode==="static"?"Applied to":"Magnitude ("+unit+")");
    const rows=$("gain-rows");rows.replaceChildren();
    for(const k of result.knots){
      const tr=document.createElement("tr");
      [request.mode==="static"?"All targets":fmt(k.setpoint),fmt(k.kp,5),fmt(k.ki,5),fmt(k.kd,5)].forEach(s=>{const td=document.createElement("td");td.textContent=s;tr.append(td);});
      rows.append(tr);
    }
    setText("code",cpp(session));renderTrial();update();
  }
  async function cancel() {
    if(!busy || busy==="cancel")return;
    ++operation;busy="cancel";status("Cancelling current work…");update();
    try {await post("/api/cancel");if(computeRequest) await computeRequest.catch(()=>{});status("Cancelled.");}catch(e){problem(e.message);}
    finally{busy=null;update();}
  }
  async function tune() {
    if(busy){await cancel();return;}
    if(stopped || captureActive || capturePending)return;
    let req;
    try{req=readSettings();}catch(e){problem(e.message);return;}
    const key=++operation, model=source(),selectedAxis=axis;
    busy="tune";problem("");status("Searching controller gains…");selectTab("response");update();
    try{
      computeRequest=post("/api/tune",req);
      const r=await computeRequest;
      if(key!==operation)return;
      if(!r?.knots?.length||!r?.trials?.length||r.trials.some(t=>!t.samples?.length))throw Error("The engine returned an incomplete response.");
      session={schemaVersion:1,axis:selectedAxis,source:model,request:req,result:r};
      renderSession();status("Completed "+r.evaluations+" evaluations.");
    }catch(e){if(key===operation)problem(e.message);}
    finally {computeRequest=null;if(key===operation){busy=null;update();}}
  }
  $("settings").addEventListener("submit",e=>{e.preventDefault();void tune();});
  $("fit-run").addEventListener("click",()=>void tune());
  document.addEventListener("keydown",e=>{if((e.ctrlKey||e.metaKey)&&e.key==="Enter"){e.preventDefault();if(!$("run").disabled)void tune();}});
  function renderFit() {
    if(!fit)return;
    const unit=axes[fitAxis].unit;
    setHidden("fitted-model",false);
    setText("fit-info",fitName+" · "+fit.sampleCount+" samples at "+fmt(fit.dt*1000,1)+" ms · velocity R² "+fmt(fit.fitR2)+" · position RMSE "+fmt(fit.positionRmse)+" "+unit);
    setText("fit-velocity",fmt(fit.maxVelocity)+" "+unit+"/s");
    setText("fit-tau",fmt(fit.timeConstant)+" s");setText("fit-deadzone",fmt(fit.deadzone));
    setText("fit-warning",(fit.warning||"")+(Math.abs(fit.dt-0.01)>0.003?" The fitter uses recorded timestamps; exported PID gains assume a 10 ms controller tick.":""));
    window.PlusTuneCharts.renderCalibration($("calibration-chart"),{trace:fit.trace||[],unit});
  }
  async function identify(csv,name) {
    if(busy||captureActive||capturePending||stopped)return;
    if(new Blob([csv]).size>4*1024*1024){problem("Use a CSV file smaller than 4 MiB.");return;}
    const key=++operation,selectedAxis=axis;
    busy="fit";problem("");status("Fitting measured plant model…");update();
    try{
      computeRequest=api("/api/identify",{method:"POST",headers:{"Content-Type":"text/plain;charset=utf-8"},body:csv});
      const r=await computeRequest;
      if(key!==operation)return;
      if(!Number.isFinite(r.maxVelocity)||!Number.isFinite(r.timeConstant)||!Number.isFinite(r.deadzone))throw Error("Incomplete fitted model.");
      fit=r;fitName=name;fitAxis=selectedAxis;
      $("velocity").value=String(r.maxVelocity);$("tau").value=String(r.timeConstant);$("deadzone").value=String(r.deadzone);
      renderFit();status("Plant model applied. Run a tune to predict controller gains.");
    }catch(e){if(key===operation)problem(e.message);}
    finally{computeRequest=null;if(key===operation){busy=null;update();}}
  }
  $("import-click").addEventListener("click",()=>$("import-file").click());
  $("import-file").addEventListener("change",async()=>{
    const file=$("import-file").files[0];if(!file)return;
    $("import-file").value="";
    if(file.size>4*1024*1024){problem("Use a CSV file smaller than 4 MiB.");return;}
    try{await identify(await file.text(),file.name);}catch(e){problem(e.message);}
  });
  $("fit-example").addEventListener("click",async()=>{
    try {
      const res=await fetch("/sample-step.csv",{cache:"no-store",headers:{"X-PlusTune-Token":token}});
      if(!res.ok)throw Error("Synthetic example not bundled.");
      await identify(await res.text(),"Synthetic example CSV");
    }catch(e){problem(e.message);}
  });
  async function pullCapture() {
    if(capturePolling)return;capturePolling=true;
    try{
      const r=await api("/api/capture/status");
      captureActive=!!r.active;
      captureCSV=typeof r.csv==="string" && r.csv.length?r.csv:null;
      setText("capture-status",r.status||(captureActive?"Listening for robot telemetry…":"Ready to capture."));
      if(captureCSV && Number.isFinite(r.sampleCount)) $("capture-status").title=r.sampleCount+" received samples";
    }catch(e){setText("capture-status","Could not check capture: "+e.message);}
    finally{capturePolling=false;update();}
  }
  $("capture-start").addEventListener("click",async()=>{
    capturePending=true;captureCSV=null;problem("");update();
    try{
      await post("/api/capture/start",{port:$("port").value.trim(),prosPath:$("pros").value.trim()});
      captureActive=true;
      setText("capture-status","Listening. Hold A locally to begin the supervised trial.");
    }catch(e){setText("capture-status",e.message);}
    finally{capturePending=false;await pullCapture();}
  });
  $("capture-stop").addEventListener("click",async()=>{
    capturePending=true;update();
    try{await post("/api/capture/stop");}
    catch(e){setText("capture-status","Stop listening failed: "+e.message);}
    finally{capturePending=false;await pullCapture();}
  });
  $("capture-fit").addEventListener("click",()=>{if(captureCSV)void identify(captureCSV,"USB capture");});
  $("capture-save").addEventListener("click",()=>{if(captureCSV)download(captureCSV,"PlusTune-capture.csv","text/csv");});
  function f(value) {
    const s=Number(value.toPrecision(9)).toString();
    return (s.includes(".")||s.includes("e")?s:s+".0")+"f";
  }
  function cpp(s) {
    const {request:r,result}=s, axisInfo=axes[s.axis], k=result.knots[0];
    const pid=r.mode==="static"?k:r.initial, scheduled=r.mode!=="static";
    let out=["// Generated by PlusTune. Model estimate; verify on your robot.",
      "// Axis: "+axisInfo.label+"; units: "+axisInfo.units+"; controller tick: 10 ms.",
      "// Match output cap ±"+f(r.maxOutput)+", windup range 3, sign-flip reset and zero slew.",
      '#include "pluslib/api.hpp"',""
    ];
    if(scheduled){
      out.push("const pluslib::GainSchedule gains({");
      for(const row of result.knots)out.push("    {"+[row.setpoint,row.kp,row.ki,row.kd].map(f).join(", ")+"},");
      out.push("}, pluslib::GainScheduleMode::"+(r.mode==="motionSetpoint"?"MotionSetpoint":"ErrorMagnitude")+");","");
    }
    const tail=scheduled?", gains":"", p=[pid.kp,pid.ki,pid.kd].map(f).join(", ");
    out.push("// Standalone: call update(target - measured) at the stated tick rate.",
      "pluslib::PID tunedPID("+p+", 3.0f, true"+tail+");");
    if(r.mode==="motionSetpoint")out.push("// When starting a move: tunedPID.reset(target - measured);");
    if(s.axis!=="mechanism"){
      const angle=s.axis==="angle", tolerances=angle?"1.0f, 100, 3.0f, 250":"0.5f, 100, 1.5f, 250";
      out.push("","// Chassis: use this ControllerSettings when constructing your chassis.",
        "// Exit ranges ("+axisInfo.units+") and elapsed times (ms) below are examples, not autotuned.",
        "const pluslib::ControllerSettings "+(angle?"angularSettings":"lateralSettings")+"(",
        "    "+p+", 3.0f,", "    "+tolerances+", 0.0f"+tail+");",
        "// Pass the matching maxSpeed limit to your actual motion parameters.");
    }
    return out.join("\n")+"\n";
  }
  function csv(s){
    const rows=["group,trial,controller,target,time_s,position_"+({distance:"in",angle:"deg",mechanism:"units"}[s.axis])+",command"];
    for(const [group,ts] of [["training",s.result.trials],["intermediate",s.result.validationTrials||[]]])
      ts.forEach((trial,i)=>{for(const [controller,trace] of [["tuned",trial.samples],["baseline",trial.baselineSamples||[]]])for(const row of trace)rows.push([group,i+1,controller,row.target,row.time,row.position,row.output].join(","));});
    return rows.join("\n")+"\n";
  }
  function download(contents,name,type){
    const url=URL.createObjectURL(new Blob([contents],{type}));
    const a=document.createElement("a");
    a.href=url;a.download=name;document.body.append(a);a.click();a.remove();
    setTimeout(()=>URL.revokeObjectURL(url),1000);
    status("Saved "+name);
  }
  async function copy() {
    if(!session)return;
    const text=cpp(session);
    try{await navigator.clipboard.writeText(text);status("PlusLib C++ copied.");}
    catch(_){
      const area=document.createElement("textarea");area.classList.add("clipboard-fallback");area.value=text;document.body.append(area);area.select();
      try{if(!document.execCommand("copy"))throw Error("Clipboard unavailable.");status("PlusLib C++ copied.");}
      catch(_){status("Clipboard unavailable. Use Save C++ to download the snippet.");}
      finally{area.remove();}
    }
    $("export-menu").open=false;
  }
  $("copy-code").addEventListener("click",()=>void copy());
  $("export-copy").addEventListener("click",()=>void copy());
  for(const [id,name,type,encode] of [
    ["export-cpp","PlusTune-gains.cpp","text/plain",cpp],
    ["export-csv","PlusTune-predictions.csv","text/csv",csv],
    ["export-json","PlusTune-session.json","application/json",s=>JSON.stringify(s,null,2)]
  ]) $(id).addEventListener("click",()=>{if(!session)return;download(encode(session),name,type);$("export-menu").open=false;});
  document.addEventListener("click",event=>{if(!$("export-menu").contains(event.target))$("export-menu").open=false;});
  $("shutdown").addEventListener("click",async()=>{
    if(!confirm("Stop the local PlusTune application? Unsaved results will be lost. If a robot is moving, release A on the controller."))return;
    try{await post("/api/shutdown");}
    catch(_){}
    ++operation;stopped=true;clearInterval(timer);busy=null;status("PlusTune closed. You may close this browser tab.");update();
  });
  if(!token){problem("Launch PlusTune to start a private session.");update();return;}
  update();
  // Poll only while USB capture is active; an initial check handles reloading during capture.
  void pullCapture().then(()=>{timer=setInterval(()=>{if(captureActive&&!capturePending&&!stopped)void pullCapture();},800);if(!captureActive&&!stopped)void tune();});
})();
