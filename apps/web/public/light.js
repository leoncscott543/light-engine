"use strict";

const element = (id) => document.getElementById(id);
const nav = [...document.querySelectorAll("[data-view]")];
const commands = [...document.querySelectorAll("[data-command]")];
const launch = element("launch");
const lab = element("lab");
const optics = element("optics");
const select = element("workload");

let session;
let state;
let view = "simulation";
let timer;
let generation = 0;
let sending = false;
let tilt = 0;

function paint(canvas) {
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  if (width === 0 || height === 0) return null;
  const scale = Math.min(window.devicePixelRatio || 1, 2);
  const pixelWidth = Math.round(width * scale);
  const pixelHeight = Math.round(height * scale);
  if (canvas.width !== pixelWidth) canvas.width = pixelWidth;
  if (canvas.height !== pixelHeight) canvas.height = pixelHeight;
  const context = canvas.getContext("2d");
  context.setTransform(scale, 0, 0, scale, 0, 0);
  context.clearRect(0, 0, width, height);
  return { context, width, height };
}

function drawOptics() {
  const frame = paint(optics);
  if (!frame) return;
  const { context, width, height } = frame;
  const horizon = height * .58;
  const center = width / 2 + tilt * width * .12;
  const radius = Math.min(width * .16, height * .29);
  const line = context.createLinearGradient(0, 0, width, 0);
  line.addColorStop(0, "#090b0e");
  line.addColorStop(.5, "#667382");
  line.addColorStop(1, "#090b0e");
  context.fillStyle = line;
  context.fillRect(0, horizon, width, 1);

  for (let i = 0; i < 240; i++) {
    const angle = i * 2.3999632297;
    const ring = radius * (.9 + .12 * Math.sin(i * 12.79));
    const x = Math.cos(angle) * ring * (1 + tilt * .13);
    const y = Math.sin(angle) * ring * (.76 - tilt * .16);
    const offset = y + x * tilt * .37;
    if (Math.abs(offset) < 2) continue;
    const light = offset < 0 ? .32 + .55 * (i % 9) / 8 : .15 + .26 * (i % 7) / 6;
    context.fillStyle = `rgba(211, 229, 241, ${light})`;
    context.fillRect(center + x, horizon + offset, 1.35, 1.35);
  }
}

function drawScene() {
  const frame = paint(element("scene"));
  if (!frame) return;
  const { context, width, height } = frame;
  const histogram = state?.particles?.histogram;
  if (!histogram) return;
  const columns = histogram.width;
  const rows = histogram.height;
  const fit = Math.min((width - 32) / columns, (height - 32) / rows);
  const left = (width - columns * fit) / 2;
  const top = (height - rows * fit) / 2;
  const max = Math.max(1, ...histogram.counts);
  for (let i = 0; i < histogram.counts.length; i++) {
    const count = histogram.counts[i];
    if (count === 0) continue;
    const intensity = Math.sqrt(count / max);
    const x = left + (i % columns + .5) * fit;
    const y = top + (rows - .5 - Math.floor(i / columns)) * fit;
    const radius = Math.max(1, fit * (.14 + .26 * intensity));
    context.fillStyle = `rgba(166, 224, 234, ${.13 + intensity * .87})`;
    context.beginPath();
    context.arc(x, y, radius, 0, Math.PI * 2);
    context.fill();
  }
}

function drawBench() {
  const frame = paint(element("bench-chart"));
  const times = state?.benchmark?.timings_us;
  if (!frame || !times?.length) return;
  const { context, width, height } = frame;
  const maximum = Math.max(1, ...times);
  const step = (width - 28) / times.length;
  context.fillStyle = "#82b8c6";
  times.forEach((time, index) => {
    const bar = Math.max(1, (time / maximum) * (height - 28));
    context.fillRect(14 + index * step, height - 14 - bar, Math.max(1, step - 2), bar);
  });
}

function item(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

function metricRows(id, values) {
  element(id).replaceChildren(...values.map(([label, value]) => {
    const row = document.createElement("div");
    row.append(item("dt", label), item("dd", value));
    return row;
  }));
}

function fixed(value, places = 3) {
  return Number.isFinite(value) ? value.toFixed(places) : "—";
}

function showError(message) {
  const error = element("lab-error");
  error.hidden = !message;
  error.textContent = message || "";
}

function updateControls() {
  const running = state?.simulation?.status === "running";
  const benchmarking = state?.benchmark?.status === "running";
  const run = element("run");
  run.textContent = running ? "Pause" : "Run";
  run.dataset.command = running ? "pause" : "start";
  commands.forEach((button) => { button.disabled = sending || !state?.simulation; });
  element("step").disabled ||= running;
  element("bench-run").disabled = sending || benchmarking || !select.options.length;
  element("bench-cancel").disabled = sending || !benchmarking;
}

function update() {
  if (!state) return;
  updateControls();
  const sim = state.simulation;
  const particles = state.particles;
  const bench = state.benchmark;
  element("source").textContent = `${sim?.origin || "MOCK"} · ${state.backend?.name || "starting"}`;
  element("sim-status").textContent = sim?.status || "Starting";
  if (view === "simulation") {
    element("scene-tick").textContent = particles ? `XY · tick ${particles.tick}` : "Waiting for data";
    if (sim) metricRows("sim-metrics", [
      ["Tick", sim.tick], ["Particles", sim.particle_count.toLocaleString()],
      ["Simulation time", `${fixed(sim.sim_time)} s`],
      ["Energy error", sim.relative_energy_error == null ? "—" : sim.relative_energy_error.toExponential(3)],
      ["Integrator", sim.integrator], ["Layout", sim.layout],
    ]);
    drawScene();
  }
  if (view === "particles" && particles) {
    element("particle-tick").textContent = `Tick ${particles.tick} · ${particles.matched.toLocaleString()} matched`;
    const table = element("particle-table");
    const head = document.createElement("thead");
    const headers = document.createElement("tr");
    headers.append(...particles.columns.map((column) => item("th", column)));
    head.append(headers);
    const body = document.createElement("tbody");
    body.append(...particles.rows.map((row) => {
      const tr = document.createElement("tr");
      tr.append(...row.map((value, index) => item("td", index === 0 ? value : fixed(value, 4))));
      return tr;
    }));
    table.replaceChildren(head, body);
  }
  if (view === "benchmarks") {
    if (select.options.length !== bench.workloads.length) {
      select.replaceChildren(...bench.workloads.map((workload, index) => {
        const option = item("option", workload.name);
        option.value = String(index);
        return option;
      }));
    }
    showWorkload();
    element("bench-status").textContent = bench.status;
    metricRows("bench-metrics", bench.summary ? [
      ["Samples", bench.summary.count], ["Mean", `${fixed(bench.summary.mean_us, 1)} µs`],
      ["p95", `${fixed(bench.summary.p95_us, 1)} µs`],
    ] : [["Samples", bench.timings_us.length]]);
    drawBench();
    updateControls();
  }
  if (view === "activity") {
    element("process-list").replaceChildren(...state.processes.map((process) =>
      item("li", `${process.name} · ${process.state} · ${process.origin}`)));
    element("log-list").replaceChildren(...state.logs.slice().reverse().map((log) =>
      item("li", `${log.level} · ${log.source} · ${log.message}`)));
  }
}

function showWorkload() {
  const workload = state?.benchmark?.workloads[Number(select.value)];
  element("workload-description").textContent = workload ? `${workload.description} · ${workload.origin}` : "";
}

async function api(path, method = "GET") {
  const headers = { "X-Light-Preview": "1" };
  if (session) headers["X-Light-Session"] = session;
  const response = await fetch(`/api/${path}`, { method, headers, cache: "no-store" });
  const result = await response.json();
  if (!response.ok) {
    if (response.status === 410) session = undefined;
    throw new Error(result.error || "The preview request failed.");
  }
  return result;
}

async function poll(current) {
  try {
    const result = await api("state");
    if (current !== generation) return;
    state = result;
    showError(state.error);
    update();
  } catch (error) {
    if (current !== generation) return;
    showError(error.message);
    if (!session) return;
  }
  if (current === generation) timer = window.setTimeout(() => poll(current), 450);
}

async function enter() {
  const button = element("enter");
  const message = element("launch-status");
  button.disabled = true;
  message.textContent = "Opening the lab…";
  try {
    session = (await api("session", "POST")).session;
    launch.hidden = true;
    lab.hidden = false;
    message.textContent = "";
    element("lab-title").focus();
    generation += 1;
    poll(generation);
  } catch (error) {
    message.textContent = error.message;
  } finally {
    button.disabled = false;
  }
}

async function send(path) {
  if (!session || sending) return;
  sending = true;
  updateControls();
  try {
    await api(path, "POST");
  } catch (error) {
    showError(error.message);
  } finally {
    sending = false;
    updateControls();
  }
}

element("enter").addEventListener("click", enter);
element("home").addEventListener("click", () => {
  window.clearTimeout(timer);
  generation += 1;
  lab.hidden = true;
  launch.hidden = false;
  element("enter").focus();
  drawOptics();
});
nav.forEach((button) => button.addEventListener("click", () => {
  view = button.dataset.view;
  nav.forEach((tab) => {
    const active = tab === button;
    tab.setAttribute("aria-pressed", String(active));
    element(tab.dataset.view).hidden = !active;
  });
  update();
}));
commands.forEach((button) => button.addEventListener("click", () => send(`sim/${button.dataset.command}`)));
select.addEventListener("change", showWorkload);
element("bench-run").addEventListener("click", () => send(`bench/${select.value}`));
element("bench-cancel").addEventListener("click", () => send("bench/cancel"));
optics.addEventListener("pointermove", (event) => {
  const bounds = optics.getBoundingClientRect();
  tilt = Math.max(-1, Math.min(1, ((event.clientX - bounds.left) / bounds.width) * 2 - 1));
  drawOptics();
});
window.addEventListener("keydown", (event) => {
  if (launch.hidden || (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
  event.preventDefault();
  tilt = Math.max(-1, Math.min(1, tilt + (event.key === "ArrowLeft" ? -.15 : .15)));
  drawOptics();
});
window.addEventListener("resize", () => {
  drawOptics();
  drawScene();
  drawBench();
});
fetch("/downloads/", { method: "HEAD" }).then((response) => {
  element("downloads").hidden = !response.ok;
}).catch(() => {});
drawOptics();
