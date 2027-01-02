import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";

// Block the browser's own context menu and file drops navigating away.
window.addEventListener("contextmenu", (e) => {
  if (!(e.target as HTMLElement).closest("input, textarea")) e.preventDefault();
});
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => e.preventDefault());

/** A crash must never leave an invisible window (the page itself is see-through). */
class Guard extends React.Component<{ children: React.ReactNode }, { error?: Error }> {
  state: { error?: Error } = {};
  static getDerivedStateFromError(error: Error) { return { error }; }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="drag grid h-full place-items-center bg-[#0b0c12] p-10 text-center">
        <div className="no-drag">
          <p className="font-display text-[20px] font-semibold">Something went wrong</p>
          <p className="mt-2 max-w-md select-text text-[13px] text-white/[0.72]">{this.state.error.message}</p>
          <button className="btn-primary mt-5" onClick={() => window.location.reload()}>Reload</button>
        </div>
      </div>
    );
  }
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Guard><App /></Guard>
  </React.StrictMode>,
);
