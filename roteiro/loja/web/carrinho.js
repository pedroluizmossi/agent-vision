const somar = (itens) => itens.reduce((total, item) => total + item.preco, 0);

export async function mostrarTotal(itens) {
  const total = somar(itens);
  return `Total: R$ ${total}`;
}
