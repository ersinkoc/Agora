// Apart from `nav.ts`, as the entry asks it too (`main.tsx`) and must load nothing else for it (t-15604).
// A phone: a narrow window, or a short one on a touch screen (a phone held sideways). A tablet and every desktop window keep the
// full window.
export const PHONE_QUERY = '(max-width: 699px), (max-height: 500px) and (pointer: coarse)';
