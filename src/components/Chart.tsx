import { Area, AreaChart, Bar, BarChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";

export interface Point {
  label: string;
  value: number;
  today?: boolean;
}

function Tip({ active, payload, format }: { active?: boolean; payload?: { payload: Point }[]; format: (n: number) => string }) {
  if (!active || !payload?.length) return null;
  const p = payload[0].payload;
  return (
    <div style={{ background: "var(--surface-solid)", border: "1px solid var(--line-strong)", borderRadius: 10, padding: "8px 12px", boxShadow: "var(--shadow-1)" }}>
      <div style={{ fontSize: 12, color: "var(--text-3)" }}>{p.label}</div>
      <div style={{ fontWeight: 800, fontFamily: "var(--font-display)", fontSize: 16 }}>{format(p.value)}</div>
    </div>
  );
}

/** Smooth accent area chart, in the spirit of the reference dashboard. */
export function AccentArea({ data, height = 240, format = (n) => n.toLocaleString("fr-FR"), id = "a" }: { data: Point[]; height?: number; format?: (n: number) => string; id?: string }) {
  return (
    <ResponsiveContainer width="100%" height={height}>
      <AreaChart data={data} margin={{ top: 10, right: 6, left: -18, bottom: 0 }}>
        <defs>
          <linearGradient id={`fill-${id}`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="var(--accent)" stopOpacity={0.35} />
            <stop offset="100%" stopColor="var(--accent)" stopOpacity={0.02} />
          </linearGradient>
        </defs>
        <CartesianGrid vertical={false} stroke="var(--line)" />
        <XAxis dataKey="label" tickLine={false} axisLine={false} tick={{ fill: "var(--text-3)", fontSize: 11 }} interval="preserveStartEnd" minTickGap={24} />
        <YAxis tickLine={false} axisLine={false} tick={{ fill: "var(--text-3)", fontSize: 11 }} allowDecimals={false} tickFormatter={(v) => format(v)} width={64} />
        <Tooltip content={<Tip format={format} />} cursor={{ stroke: "var(--line-strong)" }} />
        <Area type="monotone" dataKey="value" stroke="var(--accent)" strokeWidth={2.2} fill={`url(#fill-${id})`} animationDuration={700} dot={false} activeDot={{ r: 5, fill: "var(--accent)", stroke: "var(--surface-solid)", strokeWidth: 2 }} />
      </AreaChart>
    </ResponsiveContainer>
  );
}

export function AccentBars({ data, height = 220, format = (n) => n.toLocaleString("fr-FR") }: { data: Point[]; height?: number; format?: (n: number) => string }) {
  return (
    <ResponsiveContainer width="100%" height={height}>
      <BarChart data={data} margin={{ top: 10, right: 6, left: -18, bottom: 0 }}>
        <CartesianGrid vertical={false} stroke="var(--line)" />
        <XAxis dataKey="label" tickLine={false} axisLine={false} tick={{ fill: "var(--text-3)", fontSize: 11 }} interval={0} />
        <YAxis tickLine={false} axisLine={false} tick={{ fill: "var(--text-3)", fontSize: 11 }} allowDecimals={false} width={56} tickFormatter={(v) => format(v)} />
        <Tooltip content={<Tip format={format} />} cursor={{ fill: "var(--surface)" }} />
        <Bar dataKey="value" fill="var(--accent)" radius={[6, 6, 2, 2]} animationDuration={600} />
      </BarChart>
    </ResponsiveContainer>
  );
}
