import { Card, PageHeader, Toggle } from "../../components";
import { ThemeSelector } from "../../layout/ThemeSelector";
import { LanguageSelector } from "../../layout/LanguageSelector";
import { ModeOptions } from "../../layout/ModeSelector";
import { usePreferences } from "../../lib/preferences";
import { useT } from "../../i18n/I18nProvider";
import { ModelFoldersCard } from "../model-studio/ModelFoldersCard";
import { AboutCard } from "./AboutCard";
import { DiskMemoryCard } from "./DiskMemoryCard";
import { MotionSelector } from "./MotionSelector";
import "../model-studio/model-studio.css";
import "./settings.css";

/**
 * Ajustes (T3b): Apariencia (tema, idioma, modo al abrir y animaciones),
 * Memoria en disco (T12), Almacenamiento (T5: carpetas de modelos que recuerda
 * la app) y «Acerca de».
 */
export function SettingsPage() {
  const t = useT();
  const { startMode, setStartMode, autoStart, setAutoStart } = usePreferences();
  return (
    <div className="law-settings">
      <PageHeader description={t.settings.description} />
      <Card title={t.settings.appearance}>
        <div className="law-settings__row">
          <div className="law-settings__label">
            <span className="law-settings__name">{t.settings.theme}</span>
            <span className="law-settings__hint">{t.settings.themeHint}</span>
          </div>
          <ThemeSelector />
        </div>
        <div className="law-settings__row">
          <div className="law-settings__label">
            <span className="law-settings__name">{t.settings.language}</span>
            <span className="law-settings__hint">{t.settings.languageHint}</span>
          </div>
          <LanguageSelector />
        </div>
        <div className="law-settings__row">
          <div className="law-settings__label">
            <span className="law-settings__name">{t.settings.startMode}</span>
            <span className="law-settings__hint">{t.settings.startModeHint}</span>
          </div>
          <ModeOptions label={t.settings.startMode} value={startMode} onChange={setStartMode} />
        </div>
        <MotionSelector />
      </Card>

      <Card title={t.settings.startup}>
        <Toggle
          checked={autoStart}
          onChange={setAutoStart}
          label={t.settings.autoStart}
          description={t.settings.autoStartHint}
        />
      </Card>

      <DiskMemoryCard />

      <ModelFoldersCard title={`${t.models.storage.title} · ${t.models.storage.foldersTitle}`} />

      <AboutCard />
    </div>
  );
}
