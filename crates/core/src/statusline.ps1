# O arquivo contém somente os limites. Uma falha não interrompe a linha do usuário.
$ProgressPreference = 'SilentlyContinue'
$utf8 = [Text.UTF8Encoding]::new($false)
$raw = [IO.StreamReader]::new([Console]::OpenStandardInput(), $utf8).ReadToEnd()
try {
    $limits = ($raw | ConvertFrom-Json -ErrorAction Stop).rate_limits
    if ($limits) {
        $name = 'claude'
        if ($env:CLAUDE_CONFIG_DIR) {
            $name = [IO.Path]::GetFileName($env:CLAUDE_CONFIG_DIR.TrimEnd('\','/')).TrimStart('.')
        }
        if ($name -and $name.IndexOfAny([IO.Path]::GetInvalidFileNameChars()) -lt 0) {
            [void][IO.Directory]::CreateDirectory($folder)
            $target = [IO.Path]::Combine($folder, "$name.json")
            $tmp = [IO.Path]::Combine($folder, [IO.Path]::GetRandomFileName())
            try {
                $json = @{rate_limits=$limits} | ConvertTo-Json -Depth 8 -Compress
                [IO.File]::WriteAllText($tmp, $json, $utf8)
                if ([IO.File]::Exists($target)) { [IO.File]::Replace($tmp, $target, [NullString]::Value) }
                else { [IO.File]::Move($tmp, $target) }
            } finally { [IO.File]::Delete($tmp) }
        }
    }
} catch {}
