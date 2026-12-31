// O primeiro import do `main.tsx`: um erro ao carregar os outros módulos já vai para o log.
import { installUiLog } from "@/lib/ui-log";

installUiLog();
