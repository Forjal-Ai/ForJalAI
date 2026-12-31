import { useState, type ReactNode } from "react";
import { CircleAlert } from "lucide-react";
import { Button } from "../../components";
import type { ButtonVariant } from "../../components/Button";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { openProjectPage, type ProjectPage } from "./projectLinks";

/** Abre en el navegador una página del proyecto. Si no se puede, lo dice al lado. */
export function OpenPageButton({
  page,
  icon,
  variant,
  children,
}: {
  page: ProjectPage;
  icon: ReactNode;
  variant?: ButtonVariant;
  children: ReactNode;
}) {
  const i18n = useI18n();
  const [problem, setProblem] = useState<string | null>(null);
  const open = async () => {
    setProblem(null);
    try {
      await openProjectPage(page);
    } catch (error) {
      setProblem(errorText(error, i18n));
    }
  };
  return (
    <>
      <Button
        size="sm"
        variant={variant}
        icon={icon}
        title={i18n.t.settings.opensBrowser}
        onClick={() => void open()}
      >
        {children}
      </Button>
      {problem !== null && (
        <p className="law-engine__error law-settings__problem" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {problem}
        </p>
      )}
    </>
  );
}
