import { Component, type ErrorInfo, type ReactNode } from "react";

interface State {
  error: Error | null;
}

/** Catches render errors so a bug shows a readable message instead of a black screen. */
export class ErrorBoundary extends Component<{ children: ReactNode; onReset?: () => void; label?: string }, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[Keepsy] ${this.props.label ?? "UI"} crashed`, error, info.componentStack);
  }

  reset = () => {
    this.setState({ error: null });
    this.props.onReset?.();
  };

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="empty" role="alert">
        <h3>Cet écran a rencontré un problème</h3>
        <p>{this.state.error.message}</p>
        <div className="row" style={{ justifyContent: "center", marginTop: 8 }}>
          <button className="btn primary" onClick={this.reset}>Réessayer</button>
          <button className="btn" onClick={() => window.location.reload()}>Recharger Keepsy</button>
        </div>
      </div>
    );
  }
}
