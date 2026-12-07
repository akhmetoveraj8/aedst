"use client";

import {
  Background,
  Controls,
  type Edge,
  Handle,
  MarkerType,
  MiniMap,
  type Node,
  type NodeProps,
  type OnNodesChange,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
} from "@xyflow/react";
import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import "@xyflow/react/dist/style.css";
import { FLOW_VARS, type FlowKind, KIND_STYLE } from "./flow-style";

export type { FlowKind } from "./flow-style";

export type FlowNode = {
  id: string;
  label: string;
  x: number;
  y: number;
  kind?: FlowKind;
  /** Second line under the label (a path, a protocol, a runtime such as "C++, no GC"). */
  sub?: string;
  /** Shown under the diagram when the box is selected: say what it is and why it is there. */
  desc?: string;
  width?: number;
};

export type FlowEdge = {
  from: string;
  to: string;
  label?: string;
  /** Dashed = asynchronous or optional (events, remote calls that only exist in some topologies). */
  dashed?: boolean;
  animated?: boolean;
  /** A scale-up step: drawn bold and animated, the label is the measured trigger. */
  trigger?: boolean;
};

export type FlowProps = {
  nodes: FlowNode[];
  edges: FlowEdge[];
  /** LR: arrows leave a box on its right; TB: on its bottom. */
  direction?: "LR" | "TB";
  height?: number;
  /** A line above the diagram that says what to look at. */
  caption?: string;
  /** Show the overview map (large diagrams). */
  minimap?: boolean;
  /** Hide the colour legend (it lists only the kinds the diagram uses). */
  legend?: boolean;
};

type BoxData = {
  label: string;
  sub?: string;
  kind: FlowKind;
  direction: "LR" | "TB";
  active: boolean;
  dimmed: boolean;
};

function Box({ data }: NodeProps<Node<BoxData>>) {
  const k = KIND_STYLE[data.kind];
  const target = data.direction === "LR" ? Position.Left : Position.Top;
  const source = data.direction === "LR" ? Position.Right : Position.Bottom;
  const style: CSSProperties = {
    background: k.bg,
    borderColor: data.active ? "var(--color-fd-foreground)" : k.border,
    borderStyle: k.dashed ? "dashed" : "solid",
    opacity: data.dimmed ? 0.3 : 1,
    color: "var(--color-fd-foreground)",
    boxShadow: data.active ? "0 0 0 3px color-mix(in oklab, var(--color-fd-primary) 35%, transparent)" : undefined,
  };
  return (
    <div className="rounded-lg border-2 px-3 py-2 text-center text-sm leading-tight transition-opacity" style={style}>
      <Handle type="target" position={target} style={{ opacity: 0 }} />
      <div className={k.strike ? "font-semibold line-through decoration-2" : "font-semibold"}>{data.label}</div>
      {data.sub ? <div className="mt-0.5 text-xs text-fd-muted-foreground">{data.sub}</div> : null}
      <Handle type="source" position={source} style={{ opacity: 0 }} />
    </div>
  );
}

const nodeTypes = { box: Box };

function Legend({ kinds }: { kinds: FlowKind[] }) {
  return (
    <ul className="flex flex-wrap gap-x-4 gap-y-1 border-t px-4 py-2 text-xs text-fd-muted-foreground">
      {kinds.map((kind) => {
        const k = KIND_STYLE[kind];
        return (
          <li key={kind} className="flex items-center gap-1.5">
            <span
              aria-hidden
              className="inline-block size-3 rounded-sm border-2"
              style={{ background: k.bg, borderColor: k.border, borderStyle: k.dashed ? "dashed" : "solid" }}
            />
            {k.label}
          </li>
        );
      })}
    </ul>
  );
}

function Diagram({ nodes, edges, direction = "LR", height = 360, caption, minimap = false, legend = true }: FlowProps) {
  const [selected, setSelected] = useState<string | null>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const { fitView } = useReactFlow();

  // fitView on mount runs before the container has its final size (and the sidebar or window can
  // change it later), so re-fit whenever the container is resized.
  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const refit = () => void fitView({ padding: 0.12, duration: 0 });
    const ro = new ResizeObserver(refit);
    ro.observe(el);
    refit();
    return () => ro.disconnect();
  }, [fitView]);

  // Selection comes from React Flow itself, so a click, Tab + Enter on a focused box, and a click on
  // the empty background (clears) all work the same way.
  const onNodesChange: OnNodesChange<Node<BoxData>> = useCallback((changes) => {
    const picks = changes.getByType("select");
    if (picks.length === 0) return;
    setSelected((cur) => {
      let next = cur;
      for (const c of picks) {
        if (c.selected) next = c.id;
        else if (next === c.id) next = null;
      }
      return next;
    });
  }, []);

  const connected = useMemo(() => {
    if (!selected) return null;
    const ids = new Set<string>([selected]);
    for (const e of edges) {
      if (e.from === selected) ids.add(e.to);
      if (e.to === selected) ids.add(e.from);
    }
    return ids;
  }, [selected, edges]);

  const rfNodes: Node<BoxData>[] = useMemo(
    () =>
      nodes.map((n) => ({
        id: n.id,
        type: "box",
        position: { x: n.x, y: n.y },
        width: n.width ?? 170,
        selected: selected === n.id,
        ariaLabel: n.sub ? `${n.label}, ${n.sub}` : n.label,
        data: {
          label: n.label,
          sub: n.sub,
          kind: n.kind ?? "unit",
          direction,
          active: selected === n.id,
          dimmed: connected !== null && !connected.has(n.id),
        },
        draggable: false,
        selectable: true,
      })),
    [nodes, direction, selected, connected],
  );

  const rfEdges: Edge[] = useMemo(
    () =>
      edges.map((e, i) => {
        const on = selected !== null && (e.from === selected || e.to === selected);
        return {
          id: `${e.from}-${e.to}-${i}`,
          source: e.from,
          target: e.to,
          label: e.label,
          animated: e.animated ?? e.trigger ?? false,
          selectable: false,
          markerEnd: { type: MarkerType.ArrowClosed },
          style: {
            strokeDasharray: e.dashed ? "6 4" : undefined,
            strokeWidth: on ? 2.5 : e.trigger ? 2 : 1.5,
            stroke: e.trigger ? "var(--color-fd-primary)" : undefined,
            opacity: selected !== null && !on ? 0.2 : 1,
          },
          labelStyle: { fill: "var(--color-fd-foreground)", fontSize: 12, fontWeight: e.trigger ? 600 : 400 },
          labelBgStyle: { fill: "var(--color-fd-background)", fillOpacity: 0.9 },
          labelBgPadding: [4, 2] as [number, number],
        };
      }),
    [edges, selected],
  );

  const kinds = useMemo(() => [...new Set(nodes.map((n) => n.kind ?? "unit"))], [nodes]);
  const detail = nodes.find((n) => n.id === selected);
  const detailKind = detail ? KIND_STYLE[detail.kind ?? "unit"].label : null;

  return (
    <figure className="not-prose my-6 overflow-hidden rounded-xl border bg-fd-card">
      {caption ? <figcaption className="border-b px-4 py-2 text-sm text-fd-muted-foreground">{caption}</figcaption> : null}
      <div
        ref={wrap}
        style={{ height, ...FLOW_VARS }}
        role="group"
        aria-label={caption ?? "Diagram"}
        onKeyDown={(e) => {
          if (e.key === "Escape") setSelected(null);
        }}
      >
        <ReactFlow
          nodes={rfNodes}
          edges={rfEdges}
          nodeTypes={nodeTypes}
          onNodesChange={onNodesChange}
          fitView
          fitViewOptions={{ padding: 0.12 }}
          nodesDraggable={false}
          nodesConnectable={false}
          nodesFocusable
          edgesFocusable={false}
          zoomOnScroll={false}
          preventScrolling={false}
          minZoom={0.3}
          maxZoom={1.8}
          proOptions={{ hideAttribution: true }}
        >
          <Background gap={20} size={1} />
          <Controls showInteractive={false} position="top-right" fitViewOptions={{ padding: 0.12 }} />
          {minimap ? (
            <MiniMap
              pannable
              zoomable
              position="bottom-right"
              nodeBorderRadius={6}
              nodeColor={(n) => KIND_STYLE[(n.data as BoxData).kind].border}
              ariaLabel="Overview of the diagram"
            />
          ) : null}
        </ReactFlow>
      </div>
      {legend ? <Legend kinds={kinds} /> : null}
      <div className="min-h-10 border-t px-4 py-2 text-sm" aria-live="polite">
        {detail ? (
          <>
            <span className="font-semibold">{detail.label}.</span>{" "}
            {detailKind ? <span className="text-xs uppercase tracking-wide text-fd-muted-foreground">{detailKind}. </span> : null}
            <span className="text-fd-muted-foreground">{detail.desc ?? "Click the background or press Escape to clear the selection."}</span>
          </>
        ) : (
          <span className="text-fd-muted-foreground">
            Click a box (or Tab to it and press Enter) to see what it is and follow its arrows. Bold animated arrows are
            scale-up steps; their label is the trigger.
          </span>
        )}
      </div>
    </figure>
  );
}

/** Interactive diagram: boxes and arrows laid out by hand, select a box to follow its connections. */
export function Flow(props: FlowProps) {
  return (
    <ReactFlowProvider>
      <Diagram {...props} />
    </ReactFlowProvider>
  );
}
