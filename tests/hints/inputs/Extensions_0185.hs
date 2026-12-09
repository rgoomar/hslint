{-# LANGUAGE PatternSynonyms #-} 
pattern Foo s <- Bar s _ where Foo s = Bar s s
