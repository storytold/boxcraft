# Feature names

The record that [the naming standard](https://github.com/storytold/craft-contrib/blob/main/standards/naming.md) rule 4 asks for.

| Date | Name | Where | Finding | Decision |
| --- | --- | --- | --- | --- |
| 2026-12-21 | **Remote node**, **Allow power controls for this host** | Section and checkbox on the Remote Host page | Ordinary descriptive words. "Node" is the common word for a member machine in virtualization and cluster software from unrelated makers. No register search was run. | Used as our own labels. |
| 2026-12-21 | Proxmox, Proxmox VE | Not a label. One caption on the Remote Host page, the CLI help of `remote`, [REMOTE.md](REMOTE.md), the README and FEATURES.md say that a host answering `pvesh` is compatible | The names of Proxmox Server Solutions GmbH's product. Its legal page (<https://www.proxmox.com/en/legal>) lists no trademarks and two guessed addresses for a trademark policy returned 404, so the owner's list was not found. USPTO, EUIPO and WIPO were not searched. Treated as a trademark without that check. | Never in a feature label, per rule 1. Kept only as a factual compatibility statement in help text and documentation, per rule 3. |
| 2026-12-21 | `pvesh` | Shown as the kind of host, and as `"kind": "pvesh"` in CLI output | The name of the command BoxCraft runs, shown in the documentation without a trademark sign. Rule 3 lets the name of a supported interface stay accurate. Not searched in the registers. | Used to say which command answered. A Craft owner should confirm. |
