import { Theme } from "@radix-ui/themes";
import { type RenderOptions, render } from "@testing-library/react";
import type { ReactElement, ReactNode } from "react";

/** Radix Themes components need a `<Theme>` above them, so tests render inside one. */
function WithTheme({ children }: { children: ReactNode }) {
  return <Theme>{children}</Theme>;
}

export function renderWithTheme(ui: ReactElement, options?: Omit<RenderOptions, "wrapper">) {
  return render(ui, { wrapper: WithTheme, ...options });
}
