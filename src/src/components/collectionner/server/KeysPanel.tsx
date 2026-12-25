import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type { ServerApi } from '@/API/CosmicAPI';
import type { CredentialDefinition } from '@/API/TauriAPI';

/** Keys the server uses to ask metadata providers about its books. */
export default function KeysPanel({ api }: { api: ServerApi }) {
  const { t } = useTranslation();
  const [definitions, setDefinitions] = React.useState<CredentialDefinition[]>(
    []
  );
  const [values, setValues] = React.useState<Record<string, string>>({});
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    Promise.all([api.credentialDefinitions(), api.credentials()])
      .then(([defs, saved]) => {
        setDefinitions(defs);
        setValues(saved);
      })
      .catch((e) => ToasterHandler(String(e), 'error'));
  }, [api]);

  async function save(event: React.FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      await api.saveCredentials(values);
      ToasterHandler(t('server_saved'), 'success');
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={save} className="space-y-4">
      <p className="text-sm text-muted-foreground">{t('server_keys_desc')}</p>
      {definitions.map((def) => (
        <div key={def.key} className="space-y-2">
          <Label htmlFor={`srv-key-${def.key}`}>{def.label}</Label>
          <Input
            id={`srv-key-${def.key}`}
            type={def.is_secret ? 'password' : 'text'}
            autoComplete="off"
            value={values[def.key] ?? ''}
            onChange={(e) =>
              setValues((v) => ({ ...v, [def.key]: e.target.value }))
            }
          />
          <p className="text-xs text-muted-foreground">{def.description}</p>
        </div>
      ))}
      <div className="flex justify-end">
        <Button type="submit" disabled={busy}>
          {t('save')}
        </Button>
      </div>
    </form>
  );
}
