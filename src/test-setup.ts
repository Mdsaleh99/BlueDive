// Runs before every unit test file.
import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// Remove rendered components between tests so they cannot affect each other.
afterEach(() => cleanup());
