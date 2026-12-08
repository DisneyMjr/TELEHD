import { useEffect, useState } from "react";
import { Camera, Coffee, Music, ShieldAlert } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { APP_VERSION } from "@/lib/telegram/config";
import { runtimeGetVersion, runtimeOpenUrl } from "@/lib/runtime/bridge";

const profiles = [
  { name: "Instagram", url: "https://www.instagram.com/disneymkt/", Icon: Camera },
  { name: "TikTok", url: "https://www.tiktok.com/@disneymkt", Icon: Music },
];
const coffeeUrl = import.meta.env.VITE_TELEHD_COFFEE_URL?.trim() as string | undefined;

export default function AboutSection() {
  const { t } = useTranslation("settings");
  const [version, setVersion] = useState(APP_VERSION);

  useEffect(() => {
    void runtimeGetVersion(APP_VERSION).then(setVersion);
  }, []);

  const openLink = (url: string) =>
    void runtimeOpenUrl(url).catch(() => toast.error(t("about.toasts.openLinkFailed")));

  return (
    <div className="space-y-6 select-none max-w-3xl">
      <h3 className="text-base font-semibold text-[#1F1F1F] dark:text-[#E3E3E3]">
        {t("about.title")}
      </h3>
      <div className="p-6 bg-white dark:bg-[#0c0d0f] border border-slate-200/90 dark:border-white/[0.06] rounded-2xl space-y-5 shadow-xs">
        <div className="flex items-center gap-3.5">
          <img src="/telehd.png" alt="TELEHD" className="h-12 w-12 object-contain shrink-0" />
          <div className="space-y-1">
            <div className="flex items-center gap-2.5">
              <h4 className="text-base font-semibold text-[#1F1F1F] dark:text-[#E3E3E3]">TELEHD</h4>
              <span className="rounded-full bg-blue-50 dark:bg-blue-950/40 text-[#0B57D0] dark:text-[#8ab4f8] px-2.5 py-0.5 font-mono text-xs">v{version}</span>
            </div>
            <p className="text-sm text-[#444746] dark:text-[#C4C7C5]">{t("about.developedBy", "Desenvolvido por Disney Marketing")}</p>
          </div>
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          {profiles.map(({ name, url, Icon }) => (
            <Button key={name} variant="outline" size="sm"
              onClick={() => openLink(url)}
              className="w-full rounded-full text-xs font-medium gap-2 h-9">
              <Icon className="h-3.5 w-3.5" /> {name} @disneymkt
            </Button>
          ))}
        </div>
        {coffeeUrl?.startsWith("https://") && (
          <Button onClick={() => openLink(coffeeUrl)} className="w-full rounded-full gap-2 h-10">
            <Coffee className="h-4 w-4" /> {t("about.coffee", "Me pague um café")}
          </Button>
        )}
      </div>
      <div className="flex gap-3.5 p-4 rounded-2xl border border-slate-200 dark:border-white/[0.06] text-xs text-[#444746] dark:text-[#C4C7C5]">
        <ShieldAlert className="h-4 w-4 shrink-0" />
        <div>
          <p>{t("about.upstreamCredit", "Baseado no TeleDrive de Sayan Senapati e colaboradores. Licença GPL-3.0 ou posterior.")}</p>
          <p className="mt-1">{t("about.telegramNotice", "Aplicativo independente, sem vínculo oficial com o Telegram.")}</p>
        </div>
      </div>
    </div>
  );
}
