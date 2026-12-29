// Gerado pelo agent-vision; não edite. Expõe ao Oh My Pi as ferramentas que as outras CLIs recebem pelo
// MCP do daemon: as de orquestração (só quando a tarefa pode delegar) e, por `av_tools` e `av_call`,
// todo o resto do catálogo da tarefa (conexões, skills, plugins). Sem a variável
// de ambiente, não registra nada.
const TOOLS = __TOOLS__;

export default function agentVision(pi) {
	const url = process.env.__URL_ENV__;
	if (!url) return;
	// Token desta tarefa no MCP do daemon; sem ele o daemon responde 401.
	const token = process.env.__TOKEN_ENV__ ?? "";
	const delegate = process.env.__DELEGATE_ENV__ === "1";
	// Só leitura: a CLI pediria uma aprovação que ninguém responde. O que a tarefa pode chamar, o daemon já limitou.
	const approval = process.env.__READ_ONLY_ENV__ === "1" ? "read" : "write";
	const z = pi.zod;

	let nextId = 1;
	async function rpc(method, params, signal) {
		const response = await fetch(url, {
			method: "POST",
			headers: {
				"content-type": "application/json",
				accept: "application/json",
				authorization: `Bearer ${token}`,
			},
			body: JSON.stringify({ jsonrpc: "2.0", id: nextId++, method, params }),
			signal,
		});
		const reply = await response.json();
		if (reply.error) throw new Error(reply.error.message ?? String(reply.error));
		return reply.result;
	}

	// O bloco de imagem do MCP tem o mesmo formato no Oh My Pi.
	function asContent(result) {
		const parts = result?.content ?? [];
		const images = parts.filter(part => part.type === "image" && part.data).map(({ data, mimeType }) => ({ type: "image", data, mimeType }));
		const text = parts.filter(part => part.type !== "image").map(part => part.text ?? "").join("\n");
		if (result?.isError) throw new Error(text);
		return { content: [...(text || !images.length ? [{ type: "text", text }] : []), ...images] };
	}

	// A posição do sinal de cancelamento mudou entre versões da API.
	const signalOf = rest => rest.find(value => value instanceof AbortSignal);

	if (delegate) {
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
					return asContent(await rpc("tools/call", { name: tool.name, arguments: params ?? {} }, signalOf(rest)));
				},
			});
		}
	}

	const orchestration = new Set(TOOLS.map(tool => tool.name));

	pi.registerTool({
		name: "av_tools",
		label: "agent-vision: ferramentas",
		description:
			"Lista as ferramentas que o agent-vision entrega a esta tarefa (conexões MCP, skills, " +
			"plugins), com o esquema dos argumentos e as instruções de cada fonte. Use antes de av_call.",
		parameters: z.object({}),
		approval,
		async execute(_toolCallId, _params, ...rest) {
			const signal = signalOf(rest);
			const [init, list] = await Promise.all([
				rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "omp" } }, signal),
				rpc("tools/list", {}, signal),
			]);
			const tools = (list?.tools ?? []).filter(tool => !orchestration.has(tool.name));
			const lines = tools.map(
				tool => `- ${tool.name}: ${tool.description ?? ""}\n  argumentos: ${JSON.stringify(tool.inputSchema ?? {})}`,
			);
			const text = [
				init?.instructions ? `Instruções:\n${init.instructions}` : "",
				tools.length ? `Ferramentas (chame com av_call):\n${lines.join("\n")}` : "Nenhuma ferramenta além das de orquestração.",
			]
				.filter(Boolean)
				.join("\n\n");
			return { content: [{ type: "text", text }] };
		},
	});

	pi.registerTool({
		name: "av_call",
		label: "agent-vision: chamar ferramenta",
		description:
			"Chama uma ferramenta listada por av_tools: name é o nome exato e arguments, o objeto de argumentos " +
			"no esquema dela.",
		parameters: z.object({
			name: z.string().describe("Nome exato da ferramenta, como em av_tools."),
			arguments: z.record(z.string(), z.any()).optional().describe("Argumentos da ferramenta."),
		}),
		approval,
		async execute(_toolCallId, params, ...rest) {
			return asContent(await rpc("tools/call", { name: params.name, arguments: params.arguments ?? {} }, signalOf(rest)));
		},
	});
}
