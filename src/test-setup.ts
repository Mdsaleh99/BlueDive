// Runs before every unit test file.
import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// jsdom has no ResizeObserver, which several Radix components (scroll area, tooltip) rely on.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

// Remove rendered components between tests so they cannot affect each other.
afterEach(() => cleanup());
