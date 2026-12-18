. ./ops/Common.ps1  # => import ops/Common.ps1

function Get-Clamp([int]$Turns) {
    return [Math]::Max($Turns, 0)
}

function Invoke-Wind($Turns) {
    get-clamp -Turns $Turns  # => call ::Get-Clamp
    Get-ChildItem
    Write-Capstan  # => call ops/Common.ps1::Write-Capstan
}

class Bar {
    [int] Push([int]$n) { return $this.Lean($n) }  # => call ::Bar.Lean
    [int] Lean([int]$n) { return $n }
}

Invoke-Wind 3  # => call ::Invoke-Wind
