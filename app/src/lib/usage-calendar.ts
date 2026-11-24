/** Um dia no calendário de atividade; `level` de 0 (nada) a 4 (o dia mais cheio do período). */
export interface CalendarCell {
  day: string;
  total: number;
  level: 0 | 1 | 2 | 3 | 4;
}

/** Semanas (segunda a domingo) com os dias do período; `null` completa a primeira e a última semana. */
export function calendarWeeks(days: { day: string; total: number }[]): (CalendarCell | null)[][] {
  const max = Math.max(0, ...days.map((d) => d.total));
  const weeks: (CalendarCell | null)[][] = [];
  let week: (CalendarCell | null)[] = [];
  for (const [i, { day, total }] of days.entries()) {
    // getUTCDay de uma data sem hora: 0 = domingo; a semana começa na segunda.
    const weekday = (new Date(`${day}T00:00:00Z`).getUTCDay() + 6) % 7;
    if (i === 0) week = Array(weekday).fill(null);
    else if (weekday === 0) {
      weeks.push(week);
      week = [];
    }
    const level = total <= 0 || max === 0 ? 0 : (Math.max(1, Math.ceil((total / max) * 4)) as CalendarCell["level"]);
    week.push({ day, total, level });
  }
  if (week.length > 0) weeks.push([...week, ...Array(7 - week.length).fill(null)]);
  return weeks;
}
