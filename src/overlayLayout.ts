export interface OverlaySize {
  width: number;
  height: number;
}

export interface OverlayView {
  size: OverlaySize;
  opensUp: boolean;
}

export function waitForOverlaySize(size: OverlaySize): Promise<void> {
  function matches() {
    const scale = window.devicePixelRatio;
    const tolerance = Math.max(2, scale);
    return Math.abs(window.innerWidth * scale - size.width) <= tolerance
      && Math.abs(window.innerHeight * scale - size.height) <= tolerance;
  }

  if (matches()) return Promise.resolve();
  return new Promise((resolve) => {
    function finish() {
      window.clearTimeout(timeout);
      window.removeEventListener("resize", onResize);
      resolve();
    }
    function onResize() {
      if (matches()) finish();
    }
    const timeout = window.setTimeout(finish, 450);
    window.addEventListener("resize", onResize);
    onResize();
  });
}

export function paintOverlayBeforeResize(): Promise<void> {
  if (document.hidden) return Promise.resolve();
  return new Promise((resolve) => {
    function finish() {
      window.clearTimeout(timeout);
      window.cancelAnimationFrame(frame);
      resolve();
    }
    // Allow one full paint of the hidden shell before sizing the native window.
    const timeout = window.setTimeout(finish, 90);
    let frame = window.requestAnimationFrame(() => {
      frame = window.requestAnimationFrame(finish);
    });
  });
}
