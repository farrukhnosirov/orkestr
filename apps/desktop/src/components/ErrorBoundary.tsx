/**
 * Contains a render/commit error to one widget so it cannot unmount the
 * whole window (e.g. one HUD slot blanking the HUD). Shows `fallback`
 * instead of the broken subtree and logs the error once.
 *
 * `fallback` may be a function: it receives `reset`, which mounts the
 * subtree again (a "Reload panel" button). A change of `resetKey` (e.g. the
 * active project) resets it too.
 */
import { Component, type ErrorInfo, Fragment, type ReactNode } from "react";

interface Props {
  /** What to render instead of the failed subtree. */
  fallback: ReactNode | ((reset: () => void) => ReactNode);
  /** Short name for the log line. */
  name?: string;
  /** The subtree is mounted again when this value changes. */
  resetKey?: unknown;
  children?: ReactNode;
}

interface State {
  failed: boolean;
  /** Bumped by `reset`: remounts the children with fresh state. */
  generation: number;
}

export class ErrorBoundary extends Component<Props, State> {
  override state: State = { failed: false, generation: 0 };

  static getDerivedStateFromError(): Partial<State> {
    return { failed: true };
  }

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    console.error(`${this.props.name ?? "widget"} failed`, error, info.componentStack);
  }

  override componentDidUpdate(prev: Props): void {
    if (this.state.failed && !Object.is(prev.resetKey, this.props.resetKey)) this.reset();
  }

  reset = (): void => {
    this.setState((s) => ({ failed: false, generation: s.generation + 1 }));
  };

  override render(): ReactNode {
    if (this.state.failed) {
      const { fallback } = this.props;
      return typeof fallback === "function" ? fallback(this.reset) : fallback;
    }
    // The key remounts the subtree after a reset (no stale state from the crash).
    return <Fragment key={this.state.generation}>{this.props.children}</Fragment>;
  }
}
