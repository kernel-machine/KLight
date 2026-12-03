import { describe, expect, it } from 'vitest';
import { blankDefinition, capabilityKindOf, CAPABILITY_TYPES, hasErrors, issuesAt, failureText } from './fixtureEditor';
import type { DefinitionIssue } from './protocol';

const issue = (field: string, severity: DefinitionIssue['severity'] = 'error'): DefinitionIssue => ({ field, severity, message: 'x' });

describe('fixture editor helpers', () => {
  it('a blank definition has one channel in one mode', () => {
    const d = blankDefinition();
    expect(d.channels).toHaveLength(1);
    expect(d.modes[0]?.channels).toEqual([0]);
  });

  it('every capability type has a default that names itself', () => {
    for (const t of CAPABILITY_TYPES) expect(capabilityKindOf(t).type).toBe(t);
  });

  it('finds the issues of a field and of what is inside it', () => {
    const issues = [issue('channels[2].name'), issue('channels[2].capabilities[1]'), issue('channels[20].name'), issue('channels[2]')];
    expect(issuesAt(issues, 'channels[2]')).toHaveLength(3);
    expect(issuesAt(issues, 'channels[2].capabilities')).toHaveLength(1);
    expect(hasErrors([issue('a', 'warning')])).toBe(false);
    expect(hasErrors(issues)).toBe(true);
  });

  it('reports the errors of a refused definition, not its warnings', async () => {
    const body = JSON.stringify([
      { field: 'modes', severity: 'error', message: 'no modes' },
      { field: 'physical.pan_max_deg', severity: 'warning', message: 'zero' },
    ]);
    expect(await failureText(new Response(body, { status: 400 }))).toBe('modes: no modes');
    expect(await failureText(new Response('nope', { status: 403 }))).toBe('nope');
  });
});
