import type { ReactNode } from "react";
import { Component } from "react";
import { Button } from "./controls";

/** Keeps a fault in one page from taking down the window. */
export class Boundary extends Component<{ name: string; children: ReactNode }, { error: Error | null }> {
  override state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  override render() {
    if (!this.state.error) return this.props.children;
    return (
      <div role="alert" className="flex max-w-120 flex-col items-start gap-3 p-4">
        <p>
          {this.props.name} could not be shown, because of an error in the app: {this.state.error.message}. The rest of the app and the protection are not affected.
        </p>
        <Button
          onClick={() => {
            this.setState({ error: null });
          }}
        >
          Show it again
        </Button>
      </div>
    );
  }
}
