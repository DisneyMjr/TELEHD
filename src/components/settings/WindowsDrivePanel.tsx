import { useEffect, useState } from "react";
import { HardDrive } from "lucide-react";
import { Button } from "@/components/ui/button";
import { mountWindowsDrive, supportsWindowsDrive, unmountWindowsDrive, windowsDriveStatus } from "@/lib/windowsDrive";

const letters = "DEFGHIJKLMNOPQRSTUVWXYZ".split("");

export default function WindowsDrivePanel() {
  const [letter, setLetter] = useState("T");
  const [status, setStatus] = useState<Awaited<ReturnType<typeof windowsDriveStatus>>>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!supportsWindowsDrive()) return;
    let alive = true;
    const refresh = () => void windowsDriveStatus().then((next) => {
      if (alive) setStatus(next);
    }).catch((problem) => {
      if (!alive) return;
      setError(String(problem));
      setStatus(null);
    });
    refresh();
    const timer = window.setInterval(refresh, 1000);
    return () => { alive = false; window.clearInterval(timer); };
  }, []);

  if (!supportsWindowsDrive()) return null;

  async function toggle() {
    setBusy(true);
    setError("");
    try {
      if (status) await unmountWindowsDrive();
      else await mountWindowsDrive(letter);
      setStatus(await windowsDriveStatus());
    } catch (problem) {
      setError(problem instanceof Error ? problem.message : String(problem));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-labelledby="windows-drive-heading" className="space-y-3 rounded-2xl border p-5">
      <h3 id="windows-drive-heading" className="flex items-center gap-2 text-sm font-semibold">
        <HardDrive className="h-4 w-4" /> Unidade no Explorador do Windows
      </h3>
      <p className="text-sm text-muted-foreground">
        Abra arquivos do Telegram sob demanda e copie arquivos para a unidade enquanto o TELEHD estiver aberto e desbloqueado.
      </p>
      <div className="flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2 text-sm">
          Letra
          <select value={status?.letter ?? letter} disabled={Boolean(status) || busy} onChange={(event) => setLetter(event.target.value)}
            className="h-9 rounded-md border bg-background px-2">
            {letters.map((value) => <option key={value} value={value}>{value}:</option>)}
          </select>
        </label>
        <Button onClick={() => void toggle()} disabled={busy} variant={status ? "outline" : "default"}>
          {status ? "Desmontar unidade" : "Montar como unidade"}
        </Button>
      </div>
      {status && <p role="status" className="text-sm">{status.ready
        ? `TELEHD (${status.letter}:) está disponível em Este Computador.` : "Montando a unidade…"}</p>}
      {status && <p className="text-sm text-muted-foreground">Para renomear ou excluir arquivos do Telegram, use o TELEHD.</p>}
      {status?.warning && <p role="status" className="text-sm text-muted-foreground">{status.warning}</p>}
      {error && <p role="alert" className="text-sm text-destructive break-words">{error}</p>}
    </section>
  );
}
