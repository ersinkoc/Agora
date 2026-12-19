// t-6005, t-11010: the flows Set up a flow starts from (docs/specs/flows.md "The templates Set up a flow offers"), byte for byte as `manifests/flows/` holds
// them: the text the dialog shows, and the bytes the owner signs unless they change it. The node's tests read the same files
// (crates/agora-node/tests/flow_templates.rs), so a template the window offers is one the writer and every node take.
import leadDevReview from '../../../../manifests/flows/lead-dev-review.toml?raw';
import devReview from '../../../../manifests/flows/dev-review.toml?raw';
import devTests from '../../../../manifests/flows/dev-tests.toml?raw';
import coverageReview from '../../../../manifests/flows/coverage-review.toml?raw';
import timedDevReview from '../../../../manifests/flows/timed-dev-review.toml?raw';
import unblock from '../../../../manifests/flows/unblock.toml?raw';

/** The release's first template, `lead-dev-review`: the one the dialog opens with. */
export const LEAD_DEV_REVIEW_TOML: string = leadDevReview;

export interface FlowTemplate {
  /** The flow's `name`, also its file's; its words are `flow-template-<name>` and `flow-template-<name>-about`. */
  name: string;
  text: string;
}

/** In the order the dialog offers them. */
export const FLOW_TEMPLATES: readonly FlowTemplate[] = [
  { name: 'lead-dev-review', text: leadDevReview },
  { name: 'dev-review', text: devReview },
  { name: 'dev-tests', text: devTests },
  { name: 'coverage-review', text: coverageReview },
  { name: 'timed-dev-review', text: timedDevReview },
  { name: 'unblock', text: unblock },
];

/** The template whose text this is, byte for byte. */
export const templateOf = (text: string): FlowTemplate | undefined => FLOW_TEMPLATES.find((t) => t.text === text);
