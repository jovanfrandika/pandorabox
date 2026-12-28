// Names of presets, as in Kubernetes: a name says which one is meant, so
// applying the same name again replaces it.
export const NAME = /^[a-z0-9](?:[a-z0-9-]{0,38}[a-z0-9])?$/;

/** Any text -> a name: "Night Street 2" -> "night-street-2". */
export const toName = (v, fallback = 'my-look') => String(v ?? '').normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase()
  .replace(/[^a-z0-9]+/g, '-').replace(/^-+/, '').slice(0, 40).replace(/-+$/, '') || fallback;
