{-# LANGUAGE OverloadedRecordUpdate, RebindableSyntax, OverloadedRecordDot #-}
module M where
f (x { a.b = 1 }) = 1
