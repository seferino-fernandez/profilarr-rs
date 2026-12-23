# Profilarr MCP Server

Every tool acts on the one configured Profilarr instance and carries
read-only, destructive, idempotent and open-world annotations.

Asynchronous operations return a job ID instead of a result. Follow the job
to learn the outcome; do not retry the operation blindly, since a second call
queues a second job.

Every tool annotated destructive asks for confirmation when the client
supports form elicitation. Depending on the operator's settings, other clients
either run it directly or have it refused, and the operator can turn the gate
off.

In read-only mode, tools not annotated read-only are hidden and refused.

A tool whose input schema has a `verbose` argument returns a compact view of
each item by default; pass `verbose: true` for the full model. Tools without
that argument always return their full result. The whole serialized result
has a byte budget; when a `response_too_large` error comes back, narrow the
request, for example by fetching one item instead of the list or by dropping
`verbose`.
