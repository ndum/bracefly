' A comment
Option Strict On
Imports System.Linq
Namespace Tides
    <Serializable>
    Public Class Harbor
        Inherits Place
        Private ReadOnly _rows As New List(Of Tide)
        Public Property Name As String = "It's ""a"" text"
        Public Sub New(name As String, Optional days As Integer = 3)
            MyBase.New() : Me.Name = name REM another
        End Sub
        Public Async Function Tides(ByVal days As Integer) As Task(Of Integer)
            For Each row In _rows : If row.Height > 3.5 AndAlso Not row Is Nothing Then Continue For
            Next
            Dim text = $"Tide {days}" & vbCrLf, hex = &H1F
            Select Case days : Case 1 To 3 : Return True : Case Else : Throw New Exception("no") : End Select
        End Function
    End Class
End Namespace
#If DEBUG Then
#End If
