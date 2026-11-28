// Gerado pelo agent-vision; não edite. Expõe ao Oh My Pi as ferramentas de orquestração do
// daemon, que as outras CLIs recebem por MCP. Sem a variável de ambiente, não registra nada.
const TOOLS = __TOOLS__;

export default function agentVision(pi) {
	const url = process.env.__URL_ENV__;
	if (!url) return;
	// Token desta tarefa no MCP do daemon; sem ele o daemon responde 401.
	const token = process.env.__TOKEN_ENV__ ?? "";
	const z = pi.zod;
	for (const tool of TOOLS) {
		const shape = {};
		for (const p of tool.params) {
			let schema =
				p.kind === "flag"
					? z.boolean()
					: p.kind === "number"
						? z.number()
						: p.kind === "list"
							? z.array(z.string())
							: z.string();
			schema = schema.describe(p.doc);
			shape[p.name] = p.required ? schema : schema.optional();
		}
		pi.registerTool({
			name: `av_${tool.name}`,
			label: `agent-vision: ${tool.name}`,
			description: tool.doc,
			parameters: z.object(shape),
			// Mesmo nível das ferramentas MCP: liberado no modo `write`, sem pedir aprovação.
			approval: "write",
			async execute(_toolCallId, params, ...rest) {
				// A posição do sinal de cancelamento mudou entre versões da API.
				const signal = rest.find(value => value instanceof AbortSignal);
				const response = await fetch(url, {
					method: "POST",
					headers: {
						"content-type": "application/json",
						accept: "application/json",
						authorization: `Bearer ${token}`,
					},
					body: JSON.stringify({
						jsonrpc: "2.0",
						id: 1,
						method: "tools/call",
						params: { name: tool.name, arguments: params ?? {} },
					}),
					signal,
				});
				const reply = await response.json();
				if (reply.error) throw new Error(reply.error.message);
				const text = (reply.result?.content ?? []).map(part => part.text ?? "").join("\n");
				if (reply.result?.isError) throw new Error(text);
				return { content: [{ type: "text", text }] };
			},
		});
	}
}
