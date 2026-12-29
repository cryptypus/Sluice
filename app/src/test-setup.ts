import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

// What jsdom does not have.
globalThis.ResizeObserver = class {
  constructor(private report: ResizeObserverCallback) {}
  observe(target: Element) {
    const size = [{ inlineSize: 800, blockSize: 600 }];
    this.report([{ target, borderBoxSize: size, contentBoxSize: size, contentRect: { width: 800, height: 600 } } as unknown as ResizeObserverEntry], this as unknown as ResizeObserver);
  }
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;
window.matchMedia = ((query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia;
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};
Element.prototype.scrollIntoView = () => undefined;
Element.prototype.scrollTo = () => undefined;
Object.defineProperty(HTMLElement.prototype, "offsetHeight", { value: 600, configurable: true });
Object.defineProperty(HTMLElement.prototype, "clientHeight", { value: 600, configurable: true });
Object.defineProperty(HTMLElement.prototype, "clientWidth", { value: 800, configurable: true });
Object.defineProperty(HTMLElement.prototype, "offsetWidth", { value: 800, configurable: true });

vi.mock("@tauri-apps/api/core", async () => ({ invoke: (await import("./test-service")).invoke }));
vi.mock("@tauri-apps/api/event", async () => ({ listen: (await import("./test-service")).listen }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize() {}, toggleMaximize() {}, close() {} }) }));

afterEach(() => {
  cleanup();
  localStorage.clear();
});
