{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}
module M where
f (let x = a.b in y) = 1
