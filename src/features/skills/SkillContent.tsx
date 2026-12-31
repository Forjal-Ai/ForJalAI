/**
 * Una habilidad entera, para mirarla antes de añadirla o de encenderla (T9, fase 1a):
 * lo que conviene saber de ella, el texto tal cual y todos sus archivos. Lo que no se
 * ve en un texto, aquí se marca.
 */
import { useMemo, useState } from "react";
import { TriangleAlert } from "lucide-react";
import { Tabs } from "../../components";
import { SKILL_WARNINGS, showHidden, type SkillViewDto, type SkillWarning } from "../../lib/skills";
import { useI18n } from "../../i18n/I18nProvider";
import { formatSize } from "../workspace/attachments";
import "./skills.css";

export function SkillText({ text, label }: { text: string; label: string }) {
  const t = useI18n().t.skills;
  const pieces = useMemo(() => showHidden(text), [text]);
  return (
    <pre className="law-skill-text" tabIndex={0} role="group" aria-label={label}>
      {pieces.map((piece, index) =>
        piece.hidden ? (
          <mark key={index} className="law-skill-text__hidden" title={t.hiddenChar(piece.text)}>
            {piece.text}
          </mark>
        ) : (
          piece.text
        ),
      )}
    </pre>
  );
}

/** Los avisos, siempre en el mismo orden: primero lo que más importa. */
export function SkillWarnings({
  warnings,
  leftOut,
}: {
  warnings: readonly SkillWarning[];
  leftOut: number;
}) {
  const t = useI18n().t.skills;
  const known = SKILL_WARNINGS.filter((warning) => warnings.includes(warning));
  if (known.length === 0) return null;
  return (
    <ul className="law-skill-warnings">
      {known.map((warning) => (
        <li key={warning}>
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{warning === "leftOut" ? t.warnings.leftOut(leftOut) : t.warnings[warning]}</span>
        </li>
      ))}
    </ul>
  );
}

export function SkillContent({ view }: { view: SkillViewDto }) {
  const { t: all, language } = useI18n();
  const t = all.skills;
  const [tab, setTab] = useState("text");
  return (
    <>
      <p className="law-skill-view__when">{view.description}</p>
      {view.compatibility !== null && (
        <p className="law-skill-view__note">{t.needs(view.compatibility)}</p>
      )}
      <SkillWarnings warnings={view.warnings} leftOut={view.leftOut} />
      <Tabs
        tabs={[
          { id: "text", label: t.whatModelReads },
          { id: "files", label: t.filesTab(view.files.length) },
        ]}
        activeId={tab}
        onActiveChange={setTab}
      >
        {tab === "text" ? (
          <SkillText text={view.text} label={t.whatModelReads} />
        ) : (
          <ul className="law-skill-files">
            {view.files.map((file) => (
              <li key={file.path}>
                <details>
                  <summary>
                    <span className="law-skill-files__path">{file.path}</span>
                    <span className="law-skill-files__size">{formatSize(file.bytes, language)}</span>
                  </summary>
                  {file.text === null ? (
                    <p className="law-skill-view__note">{t.noText}</p>
                  ) : (
                    <>
                      <SkillText text={file.text} label={file.path} />
                      {file.cut && <p className="law-skill-view__note">{t.textCut}</p>}
                    </>
                  )}
                </details>
              </li>
            ))}
          </ul>
        )}
      </Tabs>
    </>
  );
}
