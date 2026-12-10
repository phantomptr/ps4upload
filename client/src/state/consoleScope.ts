import { createContext, createElement, useContext, type ReactNode } from "react";

/**
 * The PS4 a tree of screens is about. App.tsx keeps one tree per recently used console; each is
 * wrapped in a scope naming its console, so a tree kept hidden behind another console still reads
 * its own PS4 (never the one now picked), and a late reply lands on the tree that asked.
 * `undefined` (outside any scope) means "the one picked on Connection".
 */
const ScopeContext = createContext<string | undefined>(undefined);

export function ConsoleScope({ addr, children }: { addr: string; children: ReactNode }) {
  return createElement(ScopeContext.Provider, { value: addr }, children);
}

/** The address the surrounding screen tree is pinned to, or undefined outside one. */
export function useConsoleScope(): string | undefined {
  return useContext(ScopeContext);
}
