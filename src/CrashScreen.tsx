/**
 * Lo que se ve cuando falla lo de dentro de la ventana (T16). Sin esto, React la deja en blanco.
 *
 * No vuelve a pintar lo que falló: recargar la ventana dejaría las conversaciones sin quien las
 * guarde (decisión 59). Se cierra ForJalAI y se abre otra vez, entera.
 */
import { Component, useState, type ReactNode } from "react";
import { RotateCcw, TriangleAlert } from "lucide-react";
import { Button } from "./components";
import { useT } from "./i18n/I18nProvider";
import { appReopen, closingScreenFailed } from "./lib/closing";
import { CopyButton } from "./features/workspace/CopyButton";

const messageOf = (error: unknown): string =>
  error instanceof Error ? `${error.name}: ${error.message}` : String(error);

export class CrashScreen extends Component<{ children: ReactNode }, { message: string | null }> {
  state = { message: null as string | null };

  static getDerivedStateFromError(error: unknown) {
    return { message: messageOf(error) };
  }

  componentDidCatch(error: unknown) {
    // Si ni eso se puede, queda lo que se ve.
    closingScreenFailed(messageOf(error)).catch(() => undefined);
  }

  render() {
    const { message } = this.state;
    return message === null ? this.props.children : <CrashPage message={message} />;
  }
}

/** Qué ha pasado, y volver a abrir ForJalAI. */
export function CrashPage({ message }: { message: string }) {
  const t = useT().notices.crash;
  const [reopening, setReopening] = useState<"no" | "yes" | "failed">("no");
  const reopen = () => {
    setReopening("yes");
    appReopen().catch(() => setReopening("failed"));
  };
  return (
    <main className="law-crash" role="alert">
      <TriangleAlert size={36} aria-hidden="true" />
      <h1>{t.title}</h1>
      <p>{t.text}</p>
      <div className="law-crash__actions">
        <Button
          variant="primary"
          icon={<RotateCcw size={16} aria-hidden="true" />}
          disabled={reopening === "yes"}
          onClick={reopen}
        >
          {reopening === "yes" ? t.reopening : t.reopen}
        </Button>
        <CopyButton text={message} label={t.copy} ariaLabel={t.copy} />
      </div>
      {reopening === "failed" && <p>{t.byHand}</p>}
      <details>
        <summary>{t.detail}</summary>
        <pre>{message}</pre>
      </details>
    </main>
  );
}
