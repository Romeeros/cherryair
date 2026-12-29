import { Activity, Cpu, MemoryStick } from "lucide-react";
import { useEffect, useRef } from "react";
import { percent } from "./shared";

interface Sample {
  timestamp: number;
  cpu: number;
  ram: number;
}

export interface MetricSummary {
  cpu: number | null;
  ramUsed: number;
  ramTotal: number;
}

export interface Metrics extends MetricSummary {
  history: Sample[];
  processes: { pid: number; name: string; cpu: number }[];
  processesReady: boolean;
}

export const initialMetrics: Metrics = {
  cpu: null, ramUsed: 0, ramTotal: 0, history: [], processes: [], processesReady: false,
};

export function ramPercent(metrics: MetricSummary) {
  return metrics.ramTotal ? 100 * metrics.ramUsed / metrics.ramTotal : null;
}

const COLORS = { cpu: "#a8efc1", ram: "#a9b6ff" };

function Trend({ history }: { history: Sample[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    if (!element) return;

    function draw(element: HTMLCanvasElement) {
      const context = element.getContext("2d");
      const { width, height } = element.getBoundingClientRect();
      if (!context || width < 1 || height < 1) return;
      const scale = window.devicePixelRatio || 1;
      element.width = Math.round(width * scale);
      element.height = Math.round(height * scale);
      context.setTransform(scale, 0, 0, scale, 0, 0);

      const top = 3;
      const bottom = height - 3;
      const y = (value: number) => bottom - (bottom - top) * Math.max(0, Math.min(value, 100)) / 100;
      context.strokeStyle = "#2a312d";
      context.lineWidth = 1;
      for (const tick of [0, 25, 50, 75, 100]) {
        context.beginPath();
        context.moveTo(0, y(tick));
        context.lineTo(width, y(tick));
        context.stroke();
      }

      if (!history.length) return;
      const latest = history[history.length - 1].timestamp;
      const x = (sample: Sample) => 2 + (width - 4) * (1 - (latest - sample.timestamp) / 60_000);
      for (const key of ["ram", "cpu"] as const) {
        context.beginPath();
        history.forEach((sample, index) => {
          if (index === 0) context.moveTo(x(sample), y(sample[key]));
          else context.lineTo(x(sample), y(sample[key]));
        });
        context.strokeStyle = COLORS[key];
        context.lineWidth = 2;
        context.lineJoin = "round";
        context.stroke();
        const last = history[history.length - 1];
        context.beginPath();
        context.arc(x(last), y(last[key]), 2, 0, Math.PI * 2);
        context.fillStyle = COLORS[key];
        context.fill();
      }
    }

    draw(element);
    const observer = new ResizeObserver(() => draw(element));
    observer.observe(element);
    return () => observer.disconnect();
  }, [history]);

  return (
    <div className="chart-frame">
      <div className="chart-scale" aria-hidden="true"><span>100%</span><span>50%</span><span>0%</span></div>
      <canvas ref={canvas} aria-label="Grafik persentase CPU dan RAM selama 60 detik" role="img" />
      <div className="chart-time" aria-hidden="true"><span>60 dtk lalu</span><span>Sekarang</span></div>
    </div>
  );
}

const formatGiB = (bytes: number) => (bytes / 1024 ** 3).toLocaleString("id-ID", { maximumFractionDigits: 1 });

export function Performance({ metrics, error }: { metrics: Metrics; error: string }) {
  return (
    <section id="panel-performance" role="tabpanel" aria-labelledby="tab-performance" className="panel performance">
      <div className="section-heading">
        <div><span className="eyebrow">MONITOR SISTEM</span><h1>Performa</h1></div>
        <span className={metrics.cpu === null ? "live pending" : "live"}>
          <span className="status-dot" />{metrics.cpu === null ? "Mengukur…" : "Langsung"}
        </span>
      </div>
      {error && <p className="feedback error" role="alert">{error}</p>}
      <div className="metrics-grid">
        <div className="metric-card cpu">
          <div className="metric-label"><Cpu size={15} /> CPU</div>
          <strong data-testid="cpu">{percent(metrics.cpu)}</strong>
          <small>Penggunaan total</small>
        </div>
        <div className="metric-card ram">
          <div className="metric-label"><MemoryStick size={15} /> RAM</div>
          <strong data-testid="ram">{percent(ramPercent(metrics))}</strong>
          <small>{metrics.ramTotal ? `${formatGiB(metrics.ramUsed)} / ${formatGiB(metrics.ramTotal)} GiB` : "Mengukur…"}</small>
        </div>
      </div>
      <div className="chart-card">
        <div className="card-heading">
          <h2>Riwayat penggunaan</h2>
          <div className="legend"><span className="cpu">CPU</span><span className="ram">RAM</span></div>
        </div>
        <Trend history={metrics.history} />
      </div>
      <div className="processes">
        <div className="card-heading"><h2><Activity size={15} /> Proses teratas</h2><small>CPU</small></div>
        {metrics.processesReady && metrics.processes.length > 0 ? (
          <ul aria-label="Tiga proses dengan penggunaan CPU tertinggi">
            {metrics.processes.map((process) => <li key={process.pid}><span title={process.name}>{process.name}</span><span>{process.cpu.toLocaleString("id-ID", { maximumFractionDigits: 1 })}%</span></li>)}
          </ul>
        ) : <p className="muted small">{metrics.processesReady ? "Belum ada proses yang bisa ditampilkan." : "Mengukur penggunaan proses…"}</p>}
      </div>
    </section>
  );
}
