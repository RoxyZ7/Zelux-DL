import { createElement } from "react";
import { act, create } from "react-test-renderer";
import { describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import type { Statistics } from "../lib/types";

vi.stubGlobal("navigator", { userAgent: "Windows" });
vi.stubGlobal("document", { body: {}, activeElement: null });
vi.stubGlobal("window", {
  setTimeout,
  clearTimeout,
  addEventListener: () => undefined,
  removeEventListener: () => undefined,
});
vi.stubGlobal("location", { search: "" });
vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
vi.mock("react-dom", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react-dom")>();
  return { ...actual, createPortal: (node: unknown) => node };
});

function makeStats(empty = false): Statistics {
  const daily = Array.from({ length: 30 }, (_, idx) => {
    const d = new Date("2026-12-14T12:00:00Z");
    d.setUTCDate(d.getUTCDate() - (29 - idx));
    return {
      date: d.toISOString().slice(0, 10),
      files: !empty && idx === 29 ? 3 : 0,
      bytes: !empty && idx === 29 ? 1024 * 1024 * 500 : 0,
    };
  });
  if (empty) {
    return {
      today: { files: 0, bytes: 0 },
      last7Days: { files: 0, bytes: 0 },
      last30Days: { files: 0, bytes: 0 },
      allTime: { files: 0, bytes: 0 },
      daily,
      topSites: [],
      topCategories: [],
    };
  }
  return {
    today: { files: 3, bytes: 1024 * 1024 * 500 },
    last7Days: { files: 5, bytes: 1024 * 1024 * 1024 },
    last30Days: { files: 12, bytes: 2 * 1024 * 1024 * 1024 },
    allTime: { files: 20, bytes: 5 * 1024 * 1024 * 1024 },
    daily,
    topSites: [{ host: "github.com", files: 10, bytes: 3 * 1024 * 1024 * 1024 }],
    topCategories: [{ category: "programs", files: 10, bytes: 3 * 1024 * 1024 * 1024 }],
  };
}

describe("StatisticsView", () => {
  it("renders empty state when there is no history", async () => {
    const getStats = vi.spyOn(api, "getStatistics").mockResolvedValue(makeStats(true));
    const { StatisticsView } = await import("./StatisticsView");
    let tree: ReturnType<typeof create>;
    await act(async () => {
      tree = create(createElement(StatisticsView));
    });
    const text = JSON.stringify(tree!.toJSON());
    expect(text).toContain("No download history yet");
    expect(text).toContain("Completed downloads will appear here automatically.");
    await act(async () => tree!.unmount());
    getStats.mockRestore();
  });

  it("renders KPIs, keyboard-focusable bars, table toggle, and clear flow", async () => {
    const getStats = vi.spyOn(api, "getStatistics").mockResolvedValue(makeStats(false));
    const clearStats = vi.spyOn(api, "clearStatistics").mockResolvedValue();
    const { StatisticsView } = await import("./StatisticsView");
    let tree: ReturnType<typeof create>;
    await act(async () => {
      tree = create(createElement(StatisticsView));
    });
    const rects = tree!.root.findAllByType("rect");
    expect(rects).toHaveLength(30);
    expect(rects[0].props.tabIndex).toBe(0);

    const text = JSON.stringify(tree!.toJSON());
    expect(text).toContain("github.com");
    expect(text).toContain("500 MB");

    const btnText = (b: { children: unknown[] }) =>
      b.children.map((c) => (typeof c === "string" ? c : "")).join("");
    const tableTab = tree!.root.findAllByType("button").find((b) => btnText(b).includes("Table"));
    expect(tableTab).toBeTruthy();
    await act(async () => {
      tableTab!.props.onClick();
    });
    expect(tree!.root.findAllByType("table")).toHaveLength(1);

    const clearBtn = tree!.root.findAllByType("button").find((b) => btnText(b).includes("Clear statistics"));
    expect(clearBtn).toBeTruthy();
    await act(async () => {
      clearBtn!.props.onClick();
    });
    expect(JSON.stringify(tree!.toJSON())).toContain("Clear download statistics?");

    await act(async () => tree!.unmount());
    getStats.mockRestore();
    clearStats.mockRestore();
  });
});
