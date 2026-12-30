# Interoperate

Brings PDKs in, and moves designs between Schemify, xschem and Cadence Virtuoso.

| Use it for | Where |
|---|---|
| Downloading SKY130, GF180MCU or SG13G2, with their symbols | the PDKs tab |
| A kit that stays on a server: only device and parameter names come here, never its models | the PDKs tab |
| A design from xschem | File > Import > xschem drawings… |
| A cell and those below it, to xschem or Virtuoso | File > Export |
| A design from Virtuoso: a file it wrote, or a library on a server you reach with `ssh` | File > Import |
| Anything finer: single cells to a server, name maps, callbacks | ask the agent |

Every transfer writes a report that names what did not cross one to one. Read it before you simulate.

It needs `schemify-interop`, installed beside Schemify. Downloads run
[ciel](https://github.com/fossi-foundation/ciel), the open kits' own installer, in a Python environment
Schemify makes for it. The library is [Interoperate](https://github.com/Scouren/Interoperate).
