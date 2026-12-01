# 用 ConsoleHost 的原生读取入口接收草稿，返回原文给当前 Shell 的执行循环。
$global:MoeDraftDirectory = $env:MOE_DRAFT_DIRECTORY
$global:MoeDraftEvents = $env:MOE_DRAFT_EVENTS
$global:MoeDraftNativeReader = $function:PSConsoleHostReadLine
$global:MoeDraftActive = $null
$global:MoeDraftPrompt = '0'
Remove-Item Env:MOE_DRAFT_BOOTSTRAP, Env:MOE_DRAFT_DIRECTORY, Env:MOE_DRAFT_EVENTS

function global:Send-MoeDraftEvent([string] $Packet) {
    # 同一条 PTY 流保序传回通知。Rust 消费标识后不更新窗口标题。
    [Console]::Write("$([char]27)]2;$global:MoeDraftEvents$Packet$([char]7)")
}

function global:PSConsoleHostReadLine {
    # 运行期间出现的嵌套提示符沿用原生编辑器。
    if ($NestedPromptLevel -gt 0 -or -not [IO.Directory]::Exists($global:MoeDraftDirectory)) {
        if ($global:MoeDraftNativeReader) { return & $global:MoeDraftNativeReader }
        return [Console]::ReadLine()
    }

    if ($null -ne $global:MoeDraftActive) {
        $global:MoeDraftPrompt = $global:MoeDraftActive
        $global:MoeDraftActive = $null
    }
    # 同一条通知确认输入起点、已完成的提交和本机目录。
    $location = $ExecutionContext.SessionState.Path.CurrentLocation
    if ($location.Provider.Name -eq 'FileSystem') {
        $directory = [Convert]::ToHexString([Text.Encoding]::UTF8.GetBytes($location.ProviderPath))
        Send-MoeDraftEvent "ready/$global:MoeDraftPrompt/$directory"
    } elseif ($global:MoeDraftPrompt -eq '0') {
        Send-MoeDraftEvent 'ready'
    } else {
        Send-MoeDraftEvent "ready/$global:MoeDraftPrompt"
    }

    $request = [IO.Path]::Combine($global:MoeDraftDirectory, 'request')
    while ([IO.Directory]::Exists($global:MoeDraftDirectory)) {
        if (-not [IO.File]::Exists($request)) {
            [Threading.Thread]::Sleep(30)
            continue
        }
        try {
            $payload = [IO.File]::ReadAllText($request, [Text.Encoding]::UTF8)
            [IO.File]::Delete($request)
        } catch [IO.IOException] {
            [Threading.Thread]::Sleep(30)
            continue
        }
        $separator = $payload.IndexOf([char]10)
        if ($separator -lt 1) { continue }
        $header = $payload.Substring(0, $separator)
        if ($header -notmatch '^([0-9]+)/([0-9]+)$') { continue }
        $promptId = $Matches[1]
        $id = $Matches[2]
        if ($promptId -cne $global:MoeDraftPrompt) {
            Send-MoeDraftEvent "reject/$id/The draft prompt has changed"
            continue
        }
        $source = $payload.Substring($separator + 1)
        $tokens = $null
        $errors = $null
        $null = [System.Management.Automation.Language.Parser]::ParseInput(
            $source, [ref] $tokens, [ref] $errors
        )
        if ($errors.Count -gt 0) {
            # 拒绝时保留提示符原位，错误通过状态通知返回。
            $message = $errors[0].Message -replace '[\x00-\x1f\x7f-\x9f]', ' '
            Send-MoeDraftEvent "reject/$id/$message"
            continue
        }
        $global:MoeDraftActive = $id
        # 草稿只由 Moe 预览。接受时在原提示符后保留一次终端回显。
        [Console]::WriteLine($source.Replace("`n", [Environment]::NewLine))
        Send-MoeDraftEvent "start/$id"
        return $source
    }
    if ($global:MoeDraftNativeReader) { return & $global:MoeDraftNativeReader }
    return [Console]::ReadLine()
}
