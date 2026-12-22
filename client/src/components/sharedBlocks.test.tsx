import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Inbox } from "lucide-react";

import { EngineError } from "../api/engine";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { canConfirm, confirmInitialFocus, promptValid, startingChoice } from "./ConfirmDialog";
import { EmptyState } from "./EmptyState";
import { ErrorCard, errorCardText } from "./ErrorCard";
import { nextEnabled, OverflowMenu } from "./OverflowMenu";
import { SegmentedControl } from "./SegmentedControl";
import { rovingIndex, tabId, Tabs } from "./Tabs";

// Test text, not shown to anyone.
const LABEL = "Save";
const TITLE = "Nothing yet";
const BODY = "Add a folder.";

describe("Button", () => {
  it("a loading button is disabled and busy, and shows a spinner in place of its icon", () => {
    const html = renderToStaticMarkup(
      <Button loading leftIcon={<i data-icon />}>
        {LABEL}
      </Button>,
    );
    expect(html).toContain("disabled");
    expect(html).toContain('aria-busy="true"');
    expect(html).toContain("animate-spin");
    expect(html).not.toContain("data-icon");
  });

  it("sizes change the padding; md is the size every existing button had", () => {
    expect(renderToStaticMarkup(<Button>x</Button>)).toContain("min-h-9");
    expect(renderToStaticMarkup(<Button size="sm">x</Button>)).toContain("min-h-8");
    expect(renderToStaticMarkup(<Button size="lg">x</Button>)).toContain("min-h-11");
  });
});

describe("Badge", () => {
  it("takes the library's tones (muted included)", () => {
    for (const tone of ["good", "accent", "muted", "warn", "bad", "neutral"] as const) {
      expect(renderToStaticMarkup(<Badge tone={tone}>x</Badge>)).toContain(`data-tone="${tone}"`);
    }
  });
});

describe("Callout and ErrorCard", () => {
  it("an error interrupts; the other tones wait their turn", () => {
    expect(renderToStaticMarkup(<Callout tone="error" title="x" />)).toContain('role="alert"');
    expect(renderToStaticMarkup(<Callout tone="info" title="x" />)).toContain('role="status"');
  });

  it("words a caught error for the user, with its details under the title", () => {
    expect(errorCardText("Sentence.\nDetails: x", undefined)).toEqual({ title: "Sentence.", detail: "Details: x" });
    expect(errorCardText("Sentence.\nDetails: x", "Couldn't load")).toEqual({
      title: "Couldn't load",
      detail: "Sentence.\nDetails: x",
    });
    const html = renderToStaticMarkup(
      <ErrorCard error={new EngineError("unreachable", "connect refused")} onRetry={() => {}} />,
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain("connect refused");
    expect(html).toContain("Retry");
  });

  it("offers the error as a question for an AI app", () => {
    expect(renderToStaticMarkup(<ErrorCard title="x" />)).toContain("Copy for an AI app");
    expect(renderToStaticMarkup(<Callout tone="error" title="x" />)).not.toContain("Copy for an AI app");
  });

  it("no Retry without onRetry", () => {
    expect(renderToStaticMarkup(<ErrorCard title="x" />)).not.toContain("Retry");
  });
});

describe("EmptyState", () => {
  it("has a heading, its words and one action", () => {
    const html = renderToStaticMarkup(
      <EmptyState icon={Inbox} title={TITLE} body={BODY} action={<button>{LABEL}</button>} headingTag="h2" />,
    );
    expect(html).toContain("<h2");
    expect(html).toContain("Nothing yet");
    expect(html).toContain("Add a folder.");
    expect(html).toContain('role="status"');
  });
});

describe("Tabs and SegmentedControl", () => {
  it("arrow keys wrap and skip disabled tabs; Home and End jump", () => {
    const off = (i: number) => i === 1;
    expect(rovingIndex("ArrowRight", 0, 3, off)).toBe(2);
    expect(rovingIndex("ArrowRight", 2, 3)).toBe(0);
    expect(rovingIndex("ArrowLeft", 0, 3)).toBe(2);
    expect(rovingIndex("Home", 2, 3)).toBe(0);
    expect(rovingIndex("End", 0, 3)).toBe(2);
    expect(rovingIndex("ArrowDown", 0, 3)).toBe(-1);
    expect(rovingIndex("ArrowRight", 0, 0)).toBe(-1);
  });

  it("only the chosen tab is in the Tab order, and its id is what the panel names", () => {
    const html = renderToStaticMarkup(
      <Tabs
        tabs={[
          { id: "app", label: "A" },
          { id: "ps4", label: "B" },
        ]}
        value="ps4"
        onChange={() => {}}
        idPrefix="settings"
        panelId="settings-panel"
      />,
    );
    expect(tabId("settings", "ps4")).toBe("settings-tab-ps4");
    expect(html).toMatch(/id="settings-tab-ps4"[^>]*aria-selected="true"[^>]*aria-controls="settings-panel"[^>]*tabindex="0"/);
    expect(html).toMatch(/id="settings-tab-app"[^>]*aria-selected="false"[^>]*tabindex="-1"/);
  });

  it("a segmented control is a radio group", () => {
    const html = renderToStaticMarkup(
      <SegmentedControl
        segments={[
          { value: "list", label: "List" },
          { value: "grid", label: "Grid" },
        ]}
        value="grid"
        onChange={() => {}}
      />,
    );
    expect(html).toContain('role="radiogroup"');
    expect(html).toMatch(/aria-checked="true"[^>]*>Grid/);
  });
});

describe("OverflowMenu", () => {
  it("arrows skip disabled and busy items", () => {
    const items = [{}, { disabled: true }, { loading: true }, {}];
    expect(nextEnabled(items, 0, 1)).toBe(3);
    expect(nextEnabled(items, 3, 1)).toBe(0);
    expect(nextEnabled(items, 0, -1)).toBe(3);
    expect(nextEnabled([{ disabled: true }], -1, 1)).toBe(-1);
  });

  it("a closed menu is just its trigger, named for screen readers", () => {
    const html = renderToStaticMarkup(<OverflowMenu items={[{ label: "Rename", onSelect: () => {} }]} />);
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('aria-label="More actions"');
    expect(html).not.toContain("Rename");
    expect(renderToStaticMarkup(<OverflowMenu items={[]} />)).toBe("");
  });
});

describe("useConfirm's rules", () => {
  it("Confirm waits for the typed name and a required box", () => {
    expect(canConfirm({}, "", false)).toBe(true);
    expect(canConfirm({ typeToConfirm: "Bloodborne" }, "blood", false)).toBe(false);
    expect(canConfirm({ typeToConfirm: "Bloodborne" }, " Bloodborne ", false)).toBe(true);
    expect(canConfirm({ checkbox: { label: "x", required: true } }, "", false)).toBe(false);
    expect(canConfirm({ checkbox: { label: "x", required: true } }, "", true)).toBe(true);
    expect(canConfirm({ checkbox: { label: "x" } }, "", false)).toBe(true);
  });

  it("opens on Cancel for a dangerous action, so a held Enter can't delete", () => {
    expect(confirmInitialFocus({ danger: true })).toBe("cancel");
    expect(confirmInitialFocus({})).toBe("confirm");
    expect(confirmInitialFocus({ danger: true, typeToConfirm: "x" })).toBe("input");
  });

  it("a question with choices starts on the given one, else the first", () => {
    const choices = [
      { value: "a", label: "A" },
      { value: "b", label: "B" },
    ];
    expect(startingChoice(choices)).toBe("a");
    expect(startingChoice(choices, "b")).toBe("b");
    expect(startingChoice(choices, "zzz")).toBe("a");
    expect(startingChoice([])).toBe("");
  });

  it("a prompt's OK needs some text unless the caller says otherwise", () => {
    expect(promptValid({}, "   ")).toBe(false);
    expect(promptValid({}, "Living room")).toBe(true);
    expect(promptValid({ valid: (v) => /^\d+$/.test(v) }, "12")).toBe(true);
    expect(promptValid({ valid: (v) => /^\d+$/.test(v) }, "x")).toBe(false);
  });
});
